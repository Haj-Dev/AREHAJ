import type { MouseEvent } from "react";

export function openGoogleOAuthPopup(event: MouseEvent<HTMLAnchorElement>) {
  event.preventDefault();
  const href = event.currentTarget.href;
  const popup = window.open(href, "google-oauth", "popup,width=520,height=720");

  if (popup) {
    popup.focus();
  } else {
    window.location.assign(href);
  }
}
