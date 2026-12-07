[![release](https://github.com/Haj-Dev/AREHAJ/actions/workflows/release.yaml/badge.svg)](https://github.com/Haj-Dev/AREHAJ/actions/workflows/release.yaml)

# AREHAJ

Action REAction but with blue sharks

## Deploy

You can deploy with the our Docker Compose file:

```bash
docker-compose up -d
```

By default, it pulls the image tags declared in your env (see `.env` file).

You can also specify the `--build` option to build the image locally instead of pulling it from Docker Hub:

```bash
docker-compose up -d --build
```
