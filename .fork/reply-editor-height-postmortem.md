# Reply editor height

PR not opened; move this record to its numbered postmortem path when opened.

## Root cause

The desktop dialog used a fixed 28rem height while its body retained the inline
composer's maximum height. Extra space therefore appeared below the controls.

## Fix

Apply the 28rem minimum to the editable body inside desktop reply dialogs and
let the existing dialog scroll container handle overflow. Keep mobile fullscreen.

## Prior art

PR #625 removed minimum body height for compact inline replies, so this rule is
scoped to desktop dialogs. PR #10231 preserves editor shrink behavior to prevent
placeholder overlap; this change retains that behavior.

## Prevention

The browser regression asserts the editable body's height instead of the outer
dialog's height and retains the narrow-viewport fullscreen check.
