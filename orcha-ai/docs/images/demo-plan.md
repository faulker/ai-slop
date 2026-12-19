---
name: "my-web-app"
goal: "Build a landing page with contact form"
model: "claude-sonnet-4-20250514"
maxBudgetUsd: 5.00
---

## setup-project

```yaml
dependsOn: []
cwd: "./my-web-app"
allowedTools: ["Bash", "Write", "Read"]
```

Initialize a Vite + React + TypeScript project with Tailwind.

## build-landing-page

```yaml
dependsOn: ["setup-project"]
cwd: "./my-web-app"
allowedTools: ["Read", "Write", "Edit", "Glob"]
```

Build a hero section, features section, and footer.

## build-contact-form

```yaml
dependsOn: ["setup-project"]
cwd: "./my-web-app"
```

Create a contact form with validation.

## integrate-and-test

```yaml
dependsOn: ["build-landing-page", "build-contact-form"]
cwd: "./my-web-app"
allowedTools: ["Read", "Write", "Edit", "Bash", "Glob", "Grep"]
```

Integrate components, run build, fix errors.
