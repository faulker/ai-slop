<div align="center">

# orcha-ai

**Run many Claude Code agents at once from a single markdown plan.**

![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux-lightgrey?style=flat-square)
![Built with](https://img.shields.io/badge/built%20with-TypeScript-blue?style=flat-square)

<img src="docs/images/demo.gif" alt="orcha-ai demo" width="720">

</div>

## What it does

You write a markdown file that lists tasks and which ones depend on which. orcha turns it into a graph, runs independent tasks in parallel with Claude Code agents, and logs everything. If a task fails, the tasks that depend on it are cancelled.

## Install

Needs Node.js and the Claude Code SDK's usual authentication.

```bash
git clone https://github.com/faulker/ai-slop.git
cd ai-slop/orcha-ai
npm install
npm run build
npm link    # puts `orcha` on your PATH
```

## Quick start

```bash
orcha init                  # answer a few questions, get a plan.md
orcha run plan.md --dry-run # check the plan without running agents
orcha run plan.md           # run it
```

Build, test, and full reference (spec format, options, logs): [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
