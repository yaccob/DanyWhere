/**
 * DanyWhere: what the page Server reads from a server's address before any
 * connection is made. The links themselves read an address of a DanyWhere
 * server in `request` of
 * src-tauri/crates/danywhere-transcription/src/server_client/wire.rs:
 * without a scheme it is `ws://`, and only `wss://` is encrypted; and the
 * base address of a Sharplight server in `Endpoint::parse` of
 * src-tauri/crates/danywhere-core/src/sharplight_server.rs: `http://` or
 * `https://` as written, and only `https://` is encrypted. What is no
 * address at all is none here either; the page's state line says that.
 */
import type { ServerKind } from "@/bindings";

/** The schemes the link of each kind of server takes, the unencrypted one
 * first, and the one it takes an address without a scheme for. */
const SCHEMES: Record<
  ServerKind,
  { plain: string; encrypted: string; bare: string | null; anyCase: boolean }
> = {
  danywhere: { plain: "ws", encrypted: "wss", bare: "ws", anyCase: true },
  sharplight: {
    plain: "http",
    encrypted: "https",
    bare: null,
    anyCase: false,
  },
};

/** The host of `address`, in lower case, and whether its scheme is the
 * unencrypted one; null for what is no address of a server of `kind`. */
const parts = (
  address: string,
  kind: ServerKind,
): { host: string; plain: boolean } | null => {
  const trimmed = address.trim();
  if (trimmed === "") return null;
  const schemes = SCHEMES[kind];
  const at = trimmed.indexOf("://");
  const written = at < 0 ? schemes.bare : trimmed.slice(0, at);
  if (written === null) return null;
  const scheme = schemes.anyCase ? written.toLowerCase() : written;
  if (scheme !== schemes.plain && scheme !== schemes.encrypted) return null;
  // Up to the path, without a user's name before the host.
  const authority = (at < 0 ? trimmed : trimmed.slice(at + 3))
    .split(/[/?#]/, 1)[0]
    .replace(/^.*@/, "");
  const host = authority.startsWith("[")
    ? authority.slice(1, authority.indexOf("]"))
    : authority.replace(/:\d*$/, "");
  if (host === "") return null;
  return { host: host.toLowerCase(), plain: scheme === schemes.plain };
};

/** Whether `host` is this computer itself: nothing sent there crosses a
 * network. */
const isThisComputer = (host: string): boolean =>
  host === "localhost" ||
  host.endsWith(".localhost") ||
  host === "::1" ||
  /^127(\.\d{1,3}){3}$/.test(host);

/** Whether `address`, of a server of `kind` (a DanyWhere server's where
 * nothing says), sends the audio and the access key in the open to another
 * computer: an unencrypted address that isn't this computer's. A VPN
 * around it can't be seen from here, so this is for a hint and never for
 * refusing an address. */
export const isOpenToTheNetwork = (
  address: string,
  kind: ServerKind = "danywhere",
): boolean => {
  const read = parts(address, kind);
  return read !== null && read.plain && !isThisComputer(read.host);
};
