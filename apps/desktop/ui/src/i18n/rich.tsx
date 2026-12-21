// Messages with elements in them: a command or path in the code face, a list of links, a button inside a sentence.
import { Fragment, isValidElement, type ReactElement, type ReactNode } from "react";
import { type MessageArgs, type MessageKey, t } from "./index";

const MARK = "\u0001";

/** `t` for a message whose arguments include elements. The message is formatted whole, with a marker in place of each
 * element, then cut at the markers, so a translation can move the elements and the sentence is never pieced together
 * from fragments. Call it from a component that uses `useT()`, so the text follows a language change. */
export function tRich(key: MessageKey, args: Record<string, MessageArgs[string] | ReactElement>): ReactNode[] {
  const nodes: ReactElement[] = [];
  const plain: MessageArgs = {};
  for (const [name, value] of Object.entries(args)) {
    if (isValidElement(value)) {
      plain[name] = `${MARK}${nodes.length}${MARK}`;
      nodes.push(value);
    } else {
      plain[name] = value;
    }
  }
  return t(key, plain)
    .split(new RegExp(`${MARK}(\\d+)${MARK}`))
    .map((part, i) => (i % 2 === 1 ? <Fragment key={i}>{nodes[Number(part)]}</Fragment> : part || null));
}
