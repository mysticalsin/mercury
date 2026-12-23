// The server asks for Touch ID or the Mac's password before sensitive changes. Only the Mac app can
// show that prompt, and it tells the server itself: a page never claims that it succeeded.
import { confirm } from "./native.ts";

export const refused = "Nothing was changed, because it was not confirmed that it is you.";

/** True once the person passed the prompt. */
export async function prove(reason: string): Promise<boolean> {
  return (await confirm(reason)) === true;
}
