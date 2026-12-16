import type { TFunction } from "i18next";
import type { Recipient, ServerHands } from "@/bindings";

/**
 * DanyWhere: the sentences that say who gets a dictation's text outside
 * this computer (`danywhere_core::words_go`), with the country of the
 * company where it can be said (user, 2026-12-16): its name in the window's
 * language (`Intl.DisplayNames`), not as a text of each locale. Where no
 * country can be said, the sentence says what is known: a provider that
 * passes the text on, one whose region decides, an address of one's own by
 * its host.
 */

const GOES_TO = "settings.postProcessing.api.provider.goesTo";
const SERVER = "settings.advanced.serverPostProcessing";

/** The name of the country `code` (ISO 3166-1 alpha-2) in `language`; the
 * code where the runtime has no name for it. */
export const countryName = (code: string, language: string): string => {
  try {
    return (
      new Intl.DisplayNames([language], { type: "region" }).of(code) ?? code
    );
  } catch {
    return code;
  }
};

/** `recipient`'s name, and the code of its country where it is known. */
const nameAndCountry = (
  recipient: Recipient,
  t: TFunction,
): [string, string | null] => {
  switch (recipient.kind) {
    case "provider":
      return [
        recipient.name,
        recipient.seat.kind === "country" ? recipient.seat.code : null,
      ];
    case "own_address":
      return [recipient.host, null];
    case "danywhere_service":
      return [t("tray.danywhereServerName"), recipient.country];
    case "server":
      return [recipient.name, null];
  }
};

/** How the sentences name `recipient`: its name, with its country where
 * it is known ("OpenAI, United States"). */
export const recipientPhrase = (
  recipient: Recipient,
  t: TFunction,
  language: string,
): string => {
  const [name, code] = nameAndCountry(recipient, t);
  return code
    ? t(`${GOES_TO}.withCountry`, {
        name,
        country: countryName(code, language),
      })
    : name;
};

/** What is known beyond the name where no country is: that the provider
 * passes the text on, or that its region decides; nothing otherwise. */
const beyond = (recipient: Recipient, t: TFunction): string[] => {
  if (recipient.kind !== "provider") return [];
  switch (recipient.seat.kind) {
    case "passes_on":
      return [t(`${GOES_TO}.passesOn`, { provider: recipient.name })];
    case "by_region":
      return [t(`${GOES_TO}.byRegion`, { provider: recipient.name })];
    default:
      return [];
  }
};

/** Sentences one after the other: a space between them, none after an
 * ideographic full stop. */
export const inARow = (sentences: string[]): string =>
  sentences.reduce(
    (text, next) =>
      text === "" ? next : `${text}${text.endsWith("。") ? "" : " "}${next}`,
    "",
  );

/** The sentence below the choice of the provider: where post-processing
 * with it sends a dictation (`recipient`; `null`: it stays here). */
export const providerSentence = (
  recipient: Recipient | null,
  t: TFunction,
  language: string,
): string => {
  if (recipient === null) return t(`${GOES_TO}.stays`);
  if (recipient.kind === "own_address") {
    return t(`${GOES_TO}.ownAddress`, { host: recipient.host });
  }
  const [name, code] = nameAndCountry(recipient, t);
  const first = code
    ? t(`${GOES_TO}.providerWithCountry`, {
        name,
        country: countryName(code, language),
      })
    : t(`${GOES_TO}.provider`, { recipient: name });
  return inARow([first, ...beyond(recipient, t)]);
};

/** The sentences of the page Server on whom the server passes a
 * dictation's text to, and whom this computer asks when it didn't
 * (`danywhere_core::words_go::server_post_processing`); none for the
 * server's own model, which the page says already, without the way back. */
export const serverSentences = (
  hands: ServerHands,
  t: TFunction,
  language: string,
): string[] => {
  const sentences: string[] = [];
  const phrase = (recipient: Recipient) =>
    recipientPhrase(recipient, t, language);
  switch (hands.to.kind) {
    case "provider":
      sentences.push(
        t(`${SERVER}.forwardsTo`, { recipient: phrase(hands.to.provider) }),
        ...beyond(hands.to.provider, t),
      );
      break;
    case "not_handed_on":
      if (hands.to.provider) {
        sentences.push(
          t(`${SERVER}.notHandedOn`, { recipient: phrase(hands.to.provider) }),
          ...beyond(hands.to.provider, t),
        );
      }
      break;
    case "own_model":
      break;
  }
  if (hands.fallback) {
    sentences.push(
      t(`${SERVER}.fallbackTo`, { recipient: phrase(hands.fallback) }),
      ...beyond(hands.fallback, t),
    );
  }
  return sentences;
};
