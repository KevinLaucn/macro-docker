# Email reply dialog

The shell owns layout and close controls. Keep reply targeting in
`email-thread` and draft persistence and delivery in `email-compose`.
Open the sender and recipient envelope by default in dialog replies; use a
248px minimum desktop body-editor height, letting the dialog follow its content
within the viewport and keeping phone replies fullscreen.
Keep the thread header's AI draft action on `mobileReplyComposer.open()`, the
shared dialog state; the fork removes the upstream inline `messages.bottomReplyOpen` API.

## Checks

From `apps/web`, run:

```sh
bunx playwright test --config src/features/email-compose/browser-test/playwright.app.config.ts --project=chromium reply-dialog.app.e2e.ts
```

Retire this shell and its hooks once upstream offers the same reply dialog and
passes the lifecycle tests.
