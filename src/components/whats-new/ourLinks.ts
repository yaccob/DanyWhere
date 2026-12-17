/**
 * DanyWhere: the addresses a link in notes from the net may go to: our
 * repository on GitHub (`https://github.com/yaccob/DanyWhere/…`) and the
 * manual's website (`https://yaccob.github.io/DanyWhere/…`), over https,
 * without a user or a port of their own. The address is read as the
 * browser reads it, so `..` can't climb out of the repository, and a path
 * with an escaped dot, slash, backslash or percent sign isn't ours either:
 * a server that decodes it once more could climb with it.
 */
const OURS: Record<string, string> = {
  "github.com": "/yaccob/DanyWhere",
  "yaccob.github.io": "/DanyWhere",
};

const ESCAPED_STEP = /%(2e|2f|5c|25)/i;

export const isOurLink = (url: string): boolean => {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return false;
  }
  if (parsed.protocol !== "https:") return false;
  if (parsed.username || parsed.password || parsed.port) return false;
  const root = OURS[parsed.hostname];
  if (root === undefined) return false;
  if (ESCAPED_STEP.test(parsed.pathname)) return false;
  return parsed.pathname === root || parsed.pathname.startsWith(`${root}/`);
};
