# Contributing to AREHAJ

When contributing to this repository, please ensure you follow the [GitHub project](https://github.com/orgs/Haj-Dev/projects/5) or that your contribution does not interfere with the project development.

## Contribution process

1. **Create a branch** with a descriptive name following the pattern `domain/kebab-case-name`.
2. **Implement your changes** and ensure all CI checks pass locally.
3. **Create a pull request** with a descriptive title following the pattern `action(domain): title` and detailed description, optionally linking it to an issue using `[relates To]`. Your PR must not target `main`.
4. Mark your PR as **"Draft"** if the work is in progress.
5. Once ready for review, change the status to **"Open"**.
6. A PR will be manually merged by an administrator when:
   - All CI checks pass
   - At least 2 approvals are received
   - At least one approval comes from a repository administrator
7. PRs are squashed then their branches are deleted.

## Coding style

### General

You are expected to produce clean, useful, and readable code. Follow these guidelines:

- Use consistent naming conventions for variables, functions, classes, etc.
- Write self-documenting code with meaningful variable names.
- Add comments only when necessary to explain complex logic.
- Keep functions short and focused on a single responsibility.
- Follow the existing codebase structure and patterns.
- Respect rules and intent of the used linters.

### Git hooks

We have a set of pre-commit hooks, running tests, linters, formatters...  
They are defined in `.githooks/`

To install them, run:

```bash
git config core.hooksPath .githooks
```

## Extending AREHAJ

Read the [architecture overview](docs/architecture.md) first.

- **Services, Actions and REActions**: follow
  [Adding Connector Actions and Reactions](backend/architecture.md#adding-connector-actions-and-reactions).
- **Workflow nodes and the workflow model**: see
  [ADR-0005](docs/ADR/0005-workflow-engine.md). A new node kind changes the
  definition types, validation and the engine together, so propose it in an ADR
  first.

## Contact

The development team can be contacted via Microsoft Teams.
