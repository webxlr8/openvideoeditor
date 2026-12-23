// Whether the open chat hears the assistant's events. A turn started from Home opens the editor first; the chat mounts
// and subscribes a moment later, and a turn sent before that would start (and could end) with nobody to show it.

let hearing = false;
const waiting = new Set<() => void>();

/** The chat subscribed to the assistant's events, or stopped listening. */
export function setChatListening(on: boolean) {
  hearing = on;
  if (!on) return;
  for (const go of [...waiting]) go();
}

/** Resolves once the chat listens, or after `limitMs`: the message is sent even when no chat could open. */
export function whenChatListens(limitMs = 10_000): Promise<void> {
  if (hearing) return Promise.resolve();
  return new Promise((resolve) => {
    const go = () => {
      clearTimeout(timer);
      waiting.delete(go);
      resolve();
    };
    const timer = setTimeout(go, limitMs);
    waiting.add(go);
  });
}
