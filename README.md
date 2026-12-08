[![release](https://github.com/Haj-Dev/AREHAJ/actions/workflows/release.yaml/badge.svg)](https://github.com/Haj-Dev/AREHAJ/actions/workflows/release.yaml)

# AREHAJ

Action REAction but with blue sharks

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

Set values for all four variables in `.env`:

| Variable | Purpose |
| --- | --- |
| `POSTGRES_USER` | PostgreSQL user name |
| `POSTGRES_PASSWORD` | PostgreSQL password |
| `POSTGRES_DB` | PostgreSQL database name |
| `SECRET_BYTES` | Secret key used to sign and encrypt cookies |

Generate a suitable secret with:

```sh
openssl rand -hex 64
```

Paste the generated value as `SECRET_BYTES` in `.env`. Keep `.env` private; it
is for local use and should not be committed.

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
