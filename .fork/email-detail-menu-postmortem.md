---
title: "fix(email): align draft action with shared reply dialog state"
date: 2026-12-08
area: "email"
severity: user-facing
source: written
---

# Email detail menu initialization

PR not opened; move this record to its numbered postmortem path when opened.

## Symptom

Opening an email detail crashed the page while constructing its title menu.
The final error named a non-iterable memo, obscuring the initial exception.

## Root cause

The shared reply dialog removed the inline `messages.bottomReplyOpen` state.
An upstream AI draft action subsequently called that removed accessor. The
customization did not watch the action factory or adapt the new caller.
That condition threw while the menu's filtered-tools memo initialized, leaving
dependent memos without values and producing the misleading iteration error.

## Fix

Use the existing shared dialog's open state for AI draft availability. Register
the integration hook and exact ownership, and watch the action factory, menu
factory and menu renderer alongside the customized thread state.

## How it was found

The production source map located the dependent menu memo. A caught-exception
breakpoint on a loaded page exposed the original missing-accessor exception.

## Prevention

Type-check the web application against the customized thread-state interface
and exercise opening an email in a browser. Retain the reply dialog lifecycle
suite; no unit test is added for a stale property call that TypeScript detects.

## Prior art

PR #11343 preserves tool identity by assigning positional keys before filtering;
this repair leaves that behavior intact. The existing reply-dialog customization
provides the shared open state used by both desktop and mobile.
