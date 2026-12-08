/**
 * DanyWhere: what the page Server reads from a DanyWhere server's address
 * before any connection is made. The link itself reads an address in
 * `request` of
 * src-tauri/crates/danywhere-transcription/src/server_client/wire.rs:
 * without a scheme it is `ws://`, and only `wss://` is encrypted. What is
 * no address at all is none here either; the page's state line says that.
 */

/** The host of `address`, in lower case, and whether its scheme is the
 * unencrypted one; null for what is no address of a server. */
const parts = (address: string): { host: string; plain: boolean } | null => {
  const trimmed = address.trim();
  if (trimmed === "") return null;
  const at = trimmed.indexOf("://");
  const scheme = at < 0 ? "ws" : trimmed.slice(0, at).toLowerCase();
  if (scheme !== "ws" && scheme !== "wss") return null;
  // Up to the path, without a user's name before the host.
  const authority = (at < 0 ? trimmed : trimmed.slice(at + 3))
    .split(/[/?#]/, 1)[0]
    .replace(/^.*@/, "");
  const host = authority.startsWith("[")
    ? authority.slice(1, authority.indexOf("]"))
    : authority.replace(/:\d*$/, "");
  if (host === "") return null;
  return { host: host.toLowerCase(), plain: scheme === "ws" };
};

/** Whether `host` is this computer itself: nothing sent there crosses a
 * network. */
const isThisComputer = (host: string): boolean =>
  host === "localhost" ||
  host.endsWith(".localhost") ||
  host === "::1" ||
  /^127(\.\d{1,3}){3}$/.test(host);

/** Whether `address` sends the audio and the access key in the open to
 * another computer: an unencrypted address that isn't this computer's. A
 * VPN around it can't be seen from here, so this is for a hint and never
 * for refusing an address. */
export const isOpenToTheNetwork = (address: string): boolean => {
  const read = parts(address);
  return read !== null && read.plain && !isThisComputer(read.host);
};
