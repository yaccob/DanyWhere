/**
 * DanyWhere: where a post-processing provider runs, as the settings show it
 * next to the provider. "local" is this computer: Apple Intelligence, or an
 * address at `localhost` or a loopback address (`127.0.0.0/8`, `::1`).
 * Everything else, a server in the local network included, is "cloud": the
 * dictation leaves the computer.
 *
 * Where an address lies is one rule with the backend's
 * (`danywhere_core::proxy_bypass::reach_of_url`, which the providers'
 * client and the sentence below the provider ask): read with a URL parser
 * as WHATWG writes it, so a scheme in capitals or a name and password
 * before an "@" are read as the request reads them, and both are held to
 * one table of cases (`src-tauri/crates/danywhere-core/src/address_reach_cases.json`).
 * An address that can't be read is never this computer.
 */
export type ProviderLocation = "local" | "cloud";

export const APPLE_INTELLIGENCE_PROVIDER_ID = "apple_intelligence";

/** Where a host lies: this computer, the local network (a private,
 * link-local or shared address, a `.local` or `.home.arpa` name, a name
 * without a dot), or anywhere else. */
export type Reach = "this_computer" | "local_network" | "elsewhere";

const reachOfV4 = (address: string): Reach | null => {
  const parts = address.split(".").map(Number);
  if (parts.length !== 4 || parts.some((p) => !Number.isInteger(p)))
    return null;
  const [a, b] = parts;
  if (a === 127) return "this_computer";
  if (
    a === 10 ||
    (a === 172 && b >= 16 && b <= 31) ||
    (a === 192 && b === 168) ||
    (a === 169 && b === 254) ||
    (a === 100 && (b & 0xc0) === 64)
  )
    return "local_network";
  return "elsewhere";
};

/** The first 16 bits of an IPv6 address as URL writes it (shortened,
 * lower case), or the embedded IPv4 address of `::ffff:a.b.c.d`. */
const reachOfV6 = (address: string): Reach => {
  if (address === "::1") return "this_computer";
  const mapped = /^::ffff:([0-9a-f]{1,4}):([0-9a-f]{1,4})$/.exec(address);
  if (mapped) {
    const high = parseInt(mapped[1], 16);
    const low = parseInt(mapped[2], 16);
    return (
      reachOfV4(`${high >> 8}.${high & 0xff}.${low >> 8}.${low & 0xff}`) ??
      "elsewhere"
    );
  }
  const first = address.startsWith("::")
    ? 0
    : parseInt(address.split(":")[0], 16);
  if ((first & 0xffc0) === 0xfe80 || (first & 0xfe00) === 0xfc00)
    return "local_network";
  return "elsewhere";
};

const reachOfName = (name: string): Reach => {
  if (name === "localhost") return "this_computer";
  if (
    name !== "" &&
    (!name.includes(".") ||
      name.endsWith(".local") ||
      name === "home.arpa" ||
      name.endsWith(".home.arpa"))
  )
    return "local_network";
  return "elsewhere";
};

/** The host of `baseUrl` as the parser reads it (lower case, without a
 * final dot, an IPv6 address in brackets) and where it lies; `null` where
 * it isn't an `http` or `https` address with a host. */
export const hostAndReachOfUrl = (
  baseUrl: string,
): { host: string; reach: Reach } | null => {
  let url: URL;
  try {
    url = new URL(baseUrl.trim());
  } catch {
    return null;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return null;
  if (url.hostname === "") return null;
  // URL normalizes the host: lower case, IPv4 in dotted form, IPv6 in
  // brackets and shortened (`[::1]`).
  const host = url.hostname.replace(/\.$/, "");
  if (host.startsWith("[")) {
    return { host, reach: reachOfV6(host.slice(1, -1)) };
  }
  const v4 = /^\d+\.\d+\.\d+\.\d+$/.test(host) ? reachOfV4(host) : null;
  return { host, reach: v4 ?? reachOfName(host) };
};

export function isLocalBaseUrl(baseUrl: string): boolean {
  return hostAndReachOfUrl(baseUrl)?.reach === "this_computer";
}

export function providerLocation(provider: {
  id: string;
  base_url: string;
}): ProviderLocation {
  if (provider.id === APPLE_INTELLIGENCE_PROVIDER_ID) return "local";
  return isLocalBaseUrl(provider.base_url) ? "local" : "cloud";
}
