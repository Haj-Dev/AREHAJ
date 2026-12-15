use async_trait::async_trait;
use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use chrono::DateTime;
use serde::Deserialize;
use serde_json::{json, Value as JsonValue};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::workflow::{
    ActionDescriptor, ActionId, ActionImpl, AuthKind, ConnectorError, Event, ExecCtx, HookKind,
    I18n, OutputSpec, Outputs, ParamSpec, PollResult, PollingAction, Reaction, ReactionDescriptor,
    ReactionId, Registry, ResolvedParams, ServiceDescriptor, ServiceId, Value, ValueType,
};

const GMAIL_API: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
const GMAIL_READ_SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";
const GMAIL_SEND_SCOPE: &str = "https://www.googleapis.com/auth/gmail.send";

pub fn register(registry: &mut Registry) -> Result<(), String> {
    let service = service_descriptor();
    let action = EmailReceived {
        descriptor: service.actions[0].clone(),
    };
    let reaction = SendEmail {
        descriptor: service.reactions[0].clone(),
    };
    let forward = ForwardEmail {
        descriptor: service.reactions[1].clone(),
    };

    registry.register_service(service)?;
    registry.register_action(ActionImpl::Poll(Arc::new(action)))?;
    registry.register_reaction(Arc::new(reaction))?;
    registry.register_reaction(Arc::new(forward))?;
    Ok(())
}

fn service_descriptor() -> ServiceDescriptor {
    let service = ServiceId("gmail".to_owned());
    let email_received = ActionDescriptor {
        id: ActionId("gmail.email_received".to_owned()),
        service: service.clone(),
        version: 1,
        description: localized("A new email arrives", "Un nouvel e-mail arrive"),
        hook: HookKind::Poll {
            default_interval_s: 60,
        },
        params: Vec::new(),
        outputs: vec![
            output(
                "message_id",
                ValueType::String,
                true,
                "Message ID",
                "ID du message",
            ),
            output("from", ValueType::Email, true, "From", "Expediteur"),
            output("subject", ValueType::String, true, "Subject", "Objet"),
            output(
                "body_text",
                ValueType::Text,
                false,
                "Body text",
                "Corps du message",
            ),
            output(
                "received_at",
                ValueType::DateTime,
                true,
                "Received at",
                "Recu le",
            ),
            output(
                "has_attachments",
                ValueType::Boolean,
                true,
                "Has attachments",
                "Contient des pieces jointes",
            ),
        ],
    };
    let send_email = ReactionDescriptor {
        id: ReactionId("gmail.send_email".to_owned()),
        service: service.clone(),
        version: 1,
        description: localized("Send an email", "Envoyer un e-mail"),
        params: vec![
            param("to", ValueType::Email, true, "To", "Destinataire"),
            param("subject", ValueType::String, true, "Subject", "Objet"),
            param("body", ValueType::Text, true, "Body", "Corps du message"),
        ],
        outputs: vec![output(
            "message_id",
            ValueType::String,
            true,
            "Sent message ID",
            "ID du message envoye",
        )],
    };
    let forward_email = ReactionDescriptor {
        id: ReactionId("gmail.forward_email".to_owned()),
        service: service.clone(),
        version: 1,
        description: localized(
            "Forward a received email (plain text)",
            "Transfer un e-mail recu (texte brut)",
        ),
        params: vec![param("to", ValueType::Email, true, "To", "Destinataire")],
        outputs: vec![output(
            "message_id",
            ValueType::String,
            true,
            "Sent message ID",
            "ID du message envoye",
        )],
    };

    ServiceDescriptor {
        id: service,
        name: localized("Gmail", "Gmail"),
        auth: AuthKind::OAuth2 {
            provider: "google".to_owned(),
            scopes: vec![GMAIL_READ_SCOPE.to_owned(), GMAIL_SEND_SCOPE.to_owned()],
        },
        actions: vec![email_received],
        reactions: vec![send_email, forward_email],
    }
}

fn localized(en: &str, fr: &str) -> I18n {
    I18n(BTreeMap::from([
        ("en".to_owned(), en.to_owned()),
        ("fr".to_owned(), fr.to_owned()),
    ]))
}

fn param(key: &str, ty: ValueType, required: bool, en: &str, fr: &str) -> ParamSpec {
    ParamSpec {
        key: key.to_owned(),
        ty,
        required,
        templatable: true,
        label: localized(en, fr),
        options: None,
    }
}

fn output(key: &str, ty: ValueType, always: bool, en: &str, fr: &str) -> OutputSpec {
    OutputSpec {
        key: key.to_owned(),
        ty,
        always,
        label: localized(en, fr),
    }
}

struct EmailReceived {
    descriptor: ActionDescriptor,
}

#[async_trait]
impl PollingAction for EmailReceived {
    fn descriptor(&self) -> &ActionDescriptor {
        &self.descriptor
    }

    async fn init_cursor(
        &self,
        ctx: &ExecCtx<'_>,
        _params: &ResolvedParams,
    ) -> Result<JsonValue, ConnectorError> {
        let token = access_token(ctx)?;
        let response = ctx
            .http
            .get(format!("{GMAIL_API}/profile"))
            .bearer_auth(token)
            .send()
            .await
            .map_err(network_error)?;
        let profile: GmailProfile = response_json(response).await?;
        Ok(json!({ "history_id": profile.history_id }))
    }

    async fn poll(
        &self,
        ctx: &ExecCtx<'_>,
        _params: &ResolvedParams,
        cursor: &JsonValue,
    ) -> Result<PollResult, ConnectorError> {
        let token = access_token(ctx)?;
        let start_history_id = cursor
            .get("history_id")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| permanent("Gmail cursor is missing history_id"))?;

        let mut page_token: Option<String> = None;
        let mut latest_history_id = start_history_id.to_owned();
        let mut message_ids = BTreeSet::new();
        loop {
            let mut request = ctx
                .http
                .get(format!("{GMAIL_API}/history"))
                .bearer_auth(token)
                .query(&[
                    ("startHistoryId", start_history_id),
                    ("historyTypes", "messageAdded"),
                ]);
            if let Some(page_token) = &page_token {
                request = request.query(&[("pageToken", page_token.as_str())]);
            }
            let response = request.send().await.map_err(network_error)?;
            let page: GmailHistoryPage = response_json(response).await?;
            if let Some(history_id) = page.history_id {
                latest_history_id = history_id;
            }
            for record in page.history.unwrap_or_default() {
                for added in record.messages_added.unwrap_or_default() {
                    if let Some(message_id) = added.message.id {
                        message_ids.insert(message_id);
                    }
                }
            }
            page_token = page.next_page_token;
            if page_token.is_none() {
                break;
            }
        }

        let mut events = Vec::with_capacity(message_ids.len());
        for message_id in message_ids {
            let response = ctx
                .http
                .get(format!("{GMAIL_API}/messages/{message_id}"))
                .bearer_auth(token)
                .query(&[("format", "full")])
                .send()
                .await
                .map_err(network_error)?;
            let message: GmailMessage = response_json(response).await?;
            if let Some(event) = message_to_event(message)? {
                events.push(event);
            }
        }

        Ok(PollResult {
            events,
            next: json!({ "history_id": latest_history_id }),
        })
    }
}

struct SendEmail {
    descriptor: ReactionDescriptor,
}

#[async_trait]
impl Reaction for SendEmail {
    fn descriptor(&self) -> &ReactionDescriptor {
        &self.descriptor
    }

    async fn execute(
        &self,
        ctx: &ExecCtx<'_>,
        params: ResolvedParams,
    ) -> Result<Outputs, ConnectorError> {
        let token = access_token(ctx)?;
        let to = required_string(&params, "to")?;
        let subject = required_string(&params, "subject")?;
        let body = required_string(&params, "body")?;
        let raw = build_raw_email(to, subject, body)?;
        send_raw_email(ctx, token, raw).await
    }
}

struct ForwardEmail {
    descriptor: ReactionDescriptor,
}

#[async_trait]
impl Reaction for ForwardEmail {
    fn descriptor(&self) -> &ReactionDescriptor {
        &self.descriptor
    }

    async fn execute(
        &self,
        ctx: &ExecCtx<'_>,
        params: ResolvedParams,
    ) -> Result<Outputs, ConnectorError> {
        let token = access_token(ctx)?;
        let to = required_string(&params, "to")?;
        let trigger = ctx
            .trigger_payload
            .ok_or_else(|| permanent("email forwarding requires an incoming email trigger"))?;
        let raw = build_forwarded_email(to, trigger)?;
        send_raw_email(ctx, token, raw).await
    }
}

async fn send_raw_email(
    ctx: &ExecCtx<'_>,
    token: &str,
    raw: String,
) -> Result<Outputs, ConnectorError> {
    let response = ctx
        .http
        .post(format!("{GMAIL_API}/messages/send"))
        .bearer_auth(token)
        .json(&json!({ "raw": raw }))
        .send()
        .await
        .map_err(network_error)?;
    let sent: GmailSentMessage = response_json(response).await?;
    let message_id = sent
        .id
        .ok_or_else(|| permanent("Gmail send response did not contain a message ID"))?;
    Ok(BTreeMap::from([(
        "message_id".to_owned(),
        Value::String(message_id),
    )]))
}

fn build_forwarded_email(to: &str, trigger: &Outputs) -> Result<String, ConnectorError> {
    let from = trigger
        .get("from")
        .and_then(|value| match value {
            Value::String(value) => Some(value.as_str()),
            _ => None,
        })
        .ok_or_else(|| permanent("incoming email did not contain a sender"))?;
    let subject = trigger
        .get("subject")
        .and_then(|value| match value {
            Value::String(value) => Some(value.as_str()),
            _ => None,
        })
        .ok_or_else(|| permanent("incoming email did not contain a subject"))?;
    let body = trigger
        .get("body_text")
        .and_then(|value| match value {
            Value::String(value) => Some(value.as_str()),
            _ => None,
        })
        .unwrap_or_default();
    let forwarded_body = format!(
        "---------- Forwarded message ---------\r\nFrom: {from}\r\nSubject: {subject}\r\n\r\n{body}"
    );
    build_raw_email(to, &format!("Fwd: {subject}"), &forwarded_body)
}

fn build_raw_email(to: &str, subject: &str, body: &str) -> Result<String, ConnectorError> {
    if to.contains(['\r', '\n']) || subject.contains(['\r', '\n']) {
        return Err(permanent(
            "email recipient and subject must not contain line breaks",
        ));
    }
    let (local, domain) = to
        .trim()
        .split_once('@')
        .ok_or_else(|| permanent("recipient must be a single email address"))?;
    if local.is_empty()
        || domain.is_empty()
        || to.chars().any(char::is_whitespace)
        || to.contains(',')
    {
        return Err(permanent("recipient must be a single email address"));
    }

    let encoded_body = STANDARD.encode(body.as_bytes());
    let wrapped_body = encoded_body
        .as_bytes()
        .chunks(76)
        .map(|line| std::str::from_utf8(line).expect("base64 is ASCII"))
        .collect::<Vec<_>>()
        .join("\r\n");
    let mime = format!(
        "To: {}\r\nSubject: {}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n",
        to.trim(), subject, wrapped_body
    );
    Ok(URL_SAFE_NO_PAD.encode(mime.as_bytes()))
}

fn message_to_event(message: GmailMessage) -> Result<Option<Event>, ConnectorError> {
    if message.label_ids.iter().any(|label| label == "SENT") {
        return Ok(None);
    }
    let message_id = message
        .id
        .ok_or_else(|| permanent("Gmail message response did not contain an ID"))?;
    let received_at_millis = message
        .internal_date
        .as_deref()
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or_else(|| permanent("Gmail message had an invalid internalDate"))?;
    let occurred_at = DateTime::from_timestamp_millis(received_at_millis)
        .ok_or_else(|| permanent("Gmail message internalDate is out of range"))?;
    let payload = message.payload.unwrap_or_default();
    let from = header_value(&payload.headers, "from").unwrap_or_default();
    let subject = header_value(&payload.headers, "subject").unwrap_or_default();
    let mut body_text = String::new();
    let mut has_attachments = false;
    collect_text_and_attachments(&payload, &mut body_text, &mut has_attachments)?;

    let mut outputs = Outputs::from([
        ("message_id".to_owned(), Value::String(message_id.clone())),
        ("from".to_owned(), Value::String(from)),
        ("subject".to_owned(), Value::String(subject)),
        ("received_at".to_owned(), Value::DateTime(occurred_at)),
        ("has_attachments".to_owned(), Value::Bool(has_attachments)),
    ]);
    if !body_text.is_empty() {
        outputs.insert("body_text".to_owned(), Value::String(body_text));
    }

    Ok(Some(Event {
        key: message_id,
        occurred_at,
        payload: outputs,
    }))
}

fn header_value(headers: &[GmailHeader], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case(name))
        .map(|header| header.value.clone())
}

fn collect_text_and_attachments(
    part: &GmailPart,
    text: &mut String,
    has_attachments: &mut bool,
) -> Result<(), ConnectorError> {
    if part
        .filename
        .as_deref()
        .is_some_and(|filename| !filename.is_empty())
        || part.body.attachment_id.is_some()
    {
        *has_attachments = true;
    }
    if part.mime_type.as_deref() == Some("text/plain") {
        if let Some(data) = &part.body.data {
            let bytes = decode_base64url(data)
                .map_err(|_| permanent("Gmail message body was not valid base64url"))?;
            let decoded = String::from_utf8(bytes)
                .map_err(|_| permanent("Gmail text body was not valid UTF-8"))?;
            if !text.is_empty() && !decoded.is_empty() {
                text.push('\n');
            }
            text.push_str(&decoded);
        }
    }
    for child in &part.parts {
        collect_text_and_attachments(child, text, has_attachments)?;
    }
    Ok(())
}

fn decode_base64url(data: &str) -> Result<Vec<u8>, base64::DecodeError> {
    URL_SAFE
        .decode(data)
        .or_else(|_| URL_SAFE_NO_PAD.decode(data))
}

fn access_token<'a>(ctx: &ExecCtx<'a>) -> Result<&'a str, ConnectorError> {
    ctx.credentials
        .map(|credentials| credentials.access_token.as_str())
        .filter(|token| !token.is_empty())
        .ok_or_else(|| permanent("Gmail connection has no access token"))
}

fn required_string<'a>(params: &'a ResolvedParams, key: &str) -> Result<&'a str, ConnectorError> {
    match params.get(key) {
        Some(Value::String(value)) if !value.trim().is_empty() || key == "body" => Ok(value),
        _ => Err(permanent(&format!(
            "required Gmail parameter '{key}' is missing or invalid"
        ))),
    }
}

fn permanent(message: &str) -> ConnectorError {
    ConnectorError::Permanent {
        message: message.to_owned(),
    }
}

fn network_error(error: reqwest::Error) -> ConnectorError {
    if error.is_timeout() || error.is_connect() {
        ConnectorError::Transient {
            message: error.to_string(),
            retry_after: None,
        }
    } else {
        permanent(&error.to_string())
    }
}

async fn response_json<T: for<'de> Deserialize<'de>>(
    response: reqwest::Response,
) -> Result<T, ConnectorError> {
    if !response.status().is_success() {
        let status = response.status();
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .map(std::time::Duration::from_secs);
        let message = response.text().await.unwrap_or_default();
        let message = if message.is_empty() {
            format!("Gmail API returned HTTP {status}")
        } else {
            format!(
                "Gmail API returned HTTP {status}: {}",
                message.chars().take(400).collect::<String>()
            )
        };
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ConnectorError::AuthRevoked);
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            return Err(ConnectorError::Transient {
                message,
                retry_after,
            });
        }
        return Err(permanent(&message));
    }
    response
        .json::<T>()
        .await
        .map_err(|error| permanent(&format!("invalid Gmail API response: {error}")))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GmailProfile {
    history_id: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GmailHistoryPage {
    history_id: Option<String>,
    history: Option<Vec<GmailHistoryRecord>>,
    next_page_token: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GmailHistoryRecord {
    messages_added: Option<Vec<GmailMessageAdded>>,
}

#[derive(Deserialize)]
struct GmailMessageAdded {
    message: GmailMessageReference,
}

#[derive(Deserialize)]
struct GmailMessageReference {
    id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GmailMessage {
    id: Option<String>,
    internal_date: Option<String>,
    #[serde(default)]
    label_ids: Vec<String>,
    payload: Option<GmailPart>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GmailPart {
    mime_type: Option<String>,
    filename: Option<String>,
    #[serde(default)]
    headers: Vec<GmailHeader>,
    #[serde(default)]
    body: GmailBody,
    #[serde(default)]
    parts: Vec<GmailPart>,
}

#[derive(Deserialize)]
struct GmailHeader {
    name: String,
    value: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GmailBody {
    attachment_id: Option<String>,
    data: Option<String>,
}

#[derive(Deserialize)]
struct GmailSentMessage {
    id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_padded_and_unpadded_base64url() {
        assert_eq!(
            decode_base64url(&URL_SAFE.encode("padded")).unwrap(),
            b"padded"
        );
        assert_eq!(
            decode_base64url(&URL_SAFE_NO_PAD.encode("unpadded")).unwrap(),
            b"unpadded"
        );
    }

    #[test]
    fn parses_received_message_outputs_and_attachment_flag() {
        let body = URL_SAFE_NO_PAD.encode("Invoice attached");
        let message: GmailMessage = serde_json::from_value(json!({
            "id": "gmail-message-123",
            "internalDate": "1796661000000",
            "payload": {
                "mimeType": "multipart/mixed",
                "headers": [
                    { "name": "From", "value": "billing@example.com" },
                    { "name": "Subject", "value": "Invoice" }
                ],
                "body": {},
                "parts": [
                    {
                        "mimeType": "text/plain",
                        "body": { "data": body }
                    },
                    {
                        "mimeType": "application/pdf",
                        "filename": "invoice.pdf",
                        "body": { "attachmentId": "attachment-1" }
                    }
                ]
            }
        }))
        .unwrap();

        let event = message_to_event(message).unwrap().unwrap();
        assert_eq!(event.key, "gmail-message-123");
        assert_eq!(
            event.payload.get("from"),
            Some(&Value::String("billing@example.com".to_owned()))
        );
        assert_eq!(
            event.payload.get("subject"),
            Some(&Value::String("Invoice".to_owned()))
        );
        assert_eq!(
            event.payload.get("body_text"),
            Some(&Value::String("Invoice attached".to_owned()))
        );
        assert_eq!(
            event.payload.get("has_attachments"),
            Some(&Value::Bool(true))
        );
    }

    #[test]
    fn ignores_sent_messages_as_trigger_events() {
        let message: GmailMessage = serde_json::from_value(json!({
            "id": "gmail-sent-message",
            "internalDate": "1796661000000",
            "labelIds": ["SENT"],
            "payload": { "mimeType": "text/plain", "body": {} }
        }))
        .unwrap();

        assert!(message_to_event(message).unwrap().is_none());
    }

    #[test]
    fn builds_base64url_mime_message_for_gmail_api() {
        let raw = build_raw_email("person@example.com", "Hello", "Line one\nLine two").unwrap();
        let decoded = String::from_utf8(URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
        assert!(decoded.starts_with("To: person@example.com\r\nSubject: Hello\r\n"));
        assert!(decoded.contains("Content-Transfer-Encoding: base64\r\n\r\n"));
        assert!(decoded.contains(&STANDARD.encode("Line one\nLine two")));
    }

    #[test]
    fn builds_forwarded_message_from_trigger_outputs() {
        let trigger = Outputs::from([
            (
                "from".to_owned(),
                Value::String("sender@example.com".to_owned()),
            ),
            (
                "subject".to_owned(),
                Value::String("Project update".to_owned()),
            ),
            (
                "body_text".to_owned(),
                Value::String("The project is on track.".to_owned()),
            ),
        ]);

        let raw = build_forwarded_email("forward@example.com", &trigger).unwrap();
        let decoded = String::from_utf8(URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
        let forwarded_body = "---------- Forwarded message ---------\r\nFrom: sender@example.com\r\nSubject: Project update\r\n\r\nThe project is on track.";

        assert!(decoded.starts_with("To: forward@example.com\r\nSubject: Fwd: Project update\r\n"));
        let encoded_body = decoded
            .split("\r\n\r\n")
            .nth(1)
            .unwrap()
            .lines()
            .collect::<String>();
        assert_eq!(
            String::from_utf8(STANDARD.decode(encoded_body).unwrap()).unwrap(),
            forwarded_body
        );
    }

    #[test]
    fn rejects_header_injection_and_multiple_recipients() {
        assert!(
            build_raw_email("person@example.com\r\nBcc: other@example.com", "Hi", "Body").is_err()
        );
        assert!(build_raw_email("one@example.com, two@example.com", "Hi", "Body").is_err());
        assert!(
            build_raw_email("person@example.com", "Hi\nBcc: other@example.com", "Body").is_err()
        );
    }

    #[test]
    fn registers_gmail_trigger_and_email_reactions_in_the_catalogue() {
        let mut registry = Registry::default();
        register(&mut registry).unwrap();

        let services = registry.service_catalogue();
        assert_eq!(services.len(), 1);
        assert_eq!(services[0].id.0, "gmail");
        assert_eq!(services[0].actions[0].id.0, "gmail.email_received");
        assert_eq!(services[0].reactions[0].id.0, "gmail.send_email");
        assert_eq!(services[0].reactions[1].id.0, "gmail.forward_email");
        assert_eq!(services[0].reactions[1].params.len(), 1);
        assert_eq!(services[0].reactions[1].params[0].key, "to");
    }
}
