/** Resolve a configured new-message sender only among sendable inboxes. */
export function configuredComposeInboxId(
  inboxes: readonly { id: string; email_address: string }[],
  runtime: unknown
): string | undefined {
  if (
    !runtime ||
    typeof runtime !== 'object' ||
    !('DEFAULT_COMPOSE_SENDER' in runtime) ||
    typeof runtime.DEFAULT_COMPOSE_SENDER !== 'string'
  )
    return undefined;
  const address = runtime.DEFAULT_COMPOSE_SENDER.trim().toLowerCase();
  return inboxes.find((inbox) => inbox.email_address.toLowerCase() === address)
    ?.id;
}
