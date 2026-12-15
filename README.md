[![release](https://github.com/Haj-Dev/AREHAJ/actions/workflows/release.yaml/badge.svg)](https://github.com/Haj-Dev/AREHAJ/actions/workflows/release.yaml)

# AREHAJ

Action REAction but with blue sharks

For how the system is built, start with the
[architecture overview](docs/architecture.md).

## Run the web app and API

The recommended setup uses Docker Compose (or Podman Compose). It builds the
Rust API and React web app, starts PostgreSQL, and serves the web app locally.

### Requirements

- Docker with the Compose plugin, or Podman with `podman compose`
- OpenSSL, to generate the application secret

### Install the requirements

On Linux, install Docker Engine, the Docker CLI, and the Compose plugin with
Docker's convenience script. Install `curl` first if it is not already
available:

```sh
# Debian or Ubuntu
sudo apt update && sudo apt install -y curl

# Fedora
sudo dnf install -y curl

# Arch Linux
sudo pacman -S --needed curl
```

Then download and run the installer:

```sh
curl -fsSL https://get.docker.com -o get-docker.sh
sudo sh get-docker.sh
```

Start the daemon and allow your user to run Docker commands without `sudo`:

```sh
sudo systemctl enable --now docker
sudo usermod -aG docker "$USER"
```

Log out and back in for the group change to take effect. Membership in the
`docker` group grants root-level privileges. For managed or production
machines, use Docker's
[distribution-specific installation guide](https://docs.docker.com/engine/install/)
instead of the convenience script. Verify the CLI and Compose plugin:

```sh
docker --version
docker compose version
```

Install OpenSSL with your package manager. For example:

```sh
# Debian or Ubuntu
sudo apt update && sudo apt install openssl

# Fedora
sudo dnf install openssl

# Arch Linux
sudo pacman -S openssl

# macOS with Homebrew
brew install openssl
```

On Windows, OpenSSL can be installed in WSL. In PowerShell, run
`wsl --install -d Ubuntu`, then open Ubuntu and run `sudo apt update && sudo apt
install openssl`.

### Configure environment

From the repository root, create your local environment file:

```sh
cp .env.example .env
```

Set the required values in `.env`. The optional image tags can be left blank
to use the defaults shown below.

| Variable | Purpose |
| --- | --- |
| `RELEASE_TAG` | Optional AREHAJ image tag; blank uses `latest` |
| `POSTGRES_USER` | Database user name; choose a name, for example `arehaj` |
| `POSTGRES_PASSWORD` | Database password; choose a strong, unique password |
| `POSTGRES_DB` | Database name; choose a name, for example `arehaj` |
| `POSTGRES_TAG` | Optional PostgreSQL image tag; blank uses `19-alpine` |
| `SECRET_BYTES` | 64-character random key used to sign cookies; generate it as shown below |
| `GOOGLE_CLIENT_ID` | OAuth client ID from Google Cloud Console; see below |
| `GOOGLE_CLIENT_SECRET` | OAuth client secret from the same Google Cloud OAuth client |
| `GOOGLE_REDIRECT_URI` | OAuth callback URL; register this exact URL in Google Cloud Console |
| `CONNECTION_ENCRYPTION_KEY` | Base64url key used to encrypt saved Google tokens; generate it as shown below |
| `SMTP_HOST` | Gmail SMTP server; use `smtp.gmail.com` |
| `SMTP_PORT` | Gmail SMTP port; use `587` for STARTTLS |
| `SMTP_USERNAME` | Your full Gmail address, such as `name@gmail.com` |
| `SMTP_PASSWORD` | A Google App Password; see instructions below |
| `MAIL_FROM` | Sender address, normally the same Gmail address; for example `AREHAJ <name@gmail.com>` |
| `PUBLIC_APP_URL` | Base URL used in verification links; local default is `http://localhost:8000` |

#### Google OAuth credentials

In [Google Cloud Console](https://console.cloud.google.com/), select or create a
project and enable the Gmail API. Configure the OAuth consent screen, then
create an OAuth client ID with application type **Web application**. Add the
value of `GOOGLE_REDIRECT_URI` to **Authorized redirect URIs**. For local
Compose development, keep the example value:
`http://localhost:8080/api/v1/oauth/google/callback`. Copy the client ID and
client secret into `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`. For a
deployed site, set `GOOGLE_REDIRECT_URI` to the public HTTPS API callback URL
and register that exact URL with Google.
Go to the "Audience" section at the left of the screen, select "Add users"
and add the emails that you want to use for your workflows.

Generate the token-encryption key from 32 random bytes:

```sh
openssl rand -base64 32 | tr '+/' '-_' | tr -d '=\n'
```

Put the output in `CONNECTION_ENCRYPTION_KEY`. Keep it private and backed up:
changing it makes previously saved Google tokens unreadable.

For Gmail, enable 2-Step Verification on your Google Account, then create an
[App Password](https://myaccount.google.com/apppasswords). Put the generated
App Password in `SMTP_PASSWORD`, not your regular Google password. App
Passwords may not be available for some accounts, including accounts managed
by an organization that disables them. Set `MAIL_FROM` to the same Gmail
address as `SMTP_USERNAME`.

Generate a suitable secret with:

```sh
openssl rand -hex 32
```

Paste the generated 64-character value as `SECRET_BYTES` in `.env`. Keep it
stable across restarts and back it up; changing it invalidates existing login
cookies. For a deployed site, change `PUBLIC_APP_URL` to the public HTTPS URL
where users open the app. Keep `.env` private; it is for local use and should
not be committed.

### Start

```sh
docker compose up --build
```

Open the web app at <http://localhost:8000>. The API is also exposed at
<http://localhost:8080>. Compose builds the service images and installs their
dependencies on the first run; subsequent builds use Docker's build cache.
Use `podman compose` in place of `docker compose` if using Podman.

Stop the services with `Ctrl+C`, or run:

```sh
docker compose down
```

PostgreSQL data is kept in a named volume when the stack is stopped. To remove
the database volume as well, run `docker compose down -v` (this deletes the
stored database data).

## Build the Android app

With `.env` configured, build a release APK using the Android Compose profile:

```sh
docker compose run --rm --build android
```

The APK is written to `out/app-release.apk`. The default target is
`android-arm64` for physical devices. For an x86 emulator, set `TARGET` in
`.env` to `android-x64` before building.

## All at once

```sh
docker compose --profile android up --build
```
