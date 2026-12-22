import i18next, { type TFunction } from "i18next";
import type {
  PostProcessGoes,
  Recipient,
  ServerHands,
  TextTo,
} from "@/bindings";
import { providerInSentence } from "@/lib/displayNames";

/**
 * DanyWhere: the sentences that say who gets a dictation's text outside
 * this computer (`danywhere_core::words_go`), with the country of the
 * company where it can be said (user, 2026-12-16): its name in the window's
 * language (`Intl.DisplayNames`), not as a text of each locale. Where no
 * country can be said, the sentence says what is known: a provider that
 * passes the text on, an address of one's own by its host and whether it
 * is in the local network.
 */

const GOES_TO = "settings.postProcessing.api.provider.goesTo";
const SERVER = "settings.advanced.serverPostProcessing";

/** The name of the country `code` (ISO 3166-1 alpha-2) in `language`: the
 * app's own (`countries.<code>`) for the countries of its list
 * (`words_go::seats`), so it reads the same on every system (Apple's ICU
 * says "China mainland", Linux's and Windows' "China"); else the runtime's,
 * and the code where the runtime has no name for it. */
export const countryName = (code: string, language: string): string => {
  const own = `countries.${code}`;
  if (i18next.exists(own, { lng: language, fallbackLng: false })) {
    return i18next.t(own, { lng: language });
  }
  try {
    return (
      new Intl.DisplayNames([language], { type: "region" }).of(code) ?? code
    );
  } catch {
    return code;
  }
};

/** `recipient`'s name as a sentence says it, and the code of its country
 * where it is known: a provider's in the language's quotation marks, a
 * host's, a server's and DanyWhere's server's as they are. */
const nameAndCountry = (
  recipient: Recipient,
  t: TFunction,
): [string, string | null] => {
  switch (recipient.kind) {
    case "provider":
      return [
        providerInSentence(recipient.name, t),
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

/** How the sentences name `recipient`: its name, a provider's in
 * quotation marks, with its country where it is known ("“OpenAI” (United
 * States)"). */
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
 * passes the text on; nothing otherwise. */
const beyond = (recipient: Recipient, t: TFunction): string[] => {
  if (recipient.kind !== "provider") return [];
  return recipient.seat.kind === "passes_on"
    ? [
        t(`${GOES_TO}.passesOn`, {
          provider: providerInSentence(recipient.name, t),
        }),
      ]
    : [];
};

/** Sentences one after the other: a space between them, none after an
 * ideographic full stop; an empty one is left out. */
export const inARow = (sentences: string[]): string =>
  sentences
    .filter((sentence) => sentence !== "")
    .reduce(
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
    return t(
      recipient.local_network
        ? `${GOES_TO}.localNetwork`
        : `${GOES_TO}.ownAddress`,
      { host: recipient.host },
    );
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

/** The sentence below the choice of the provider, on the page Post
 * Process and in the setup (`danywhere_core::words_go::post_process_goes`):
 * who really gets a dictation's text with what is set now. Where the
 * server does the post-processing instead of the provider chosen there, it
 * says so, and names that provider only where this computer asks it when
 * the server can't (the way back). */
export const postProcessSentence = (
  goes: PostProcessGoes,
  t: TFunction,
  language: string,
): string => {
  const phrase = (recipient: Recipient) =>
    recipientPhrase(recipient, t, language);
  const sentences: string[] = [];
  const to = goes.to;
  if (to === null && goes.not_now) {
    // The server was to post-process and can't now, and nobody takes its
    // place: not "stays here for post-processing".
    // DanyWhere's service in words of its own, as `serviceDoes` (its name
    // carries an article in several languages).
    const server = goes.not_now.server;
    const key = {
      not_offered: "notOffered",
      not_handed_on: "notHandedOn",
      shut_out: "shutOut",
    }[goes.not_now.kind];
    sentences.push(
      server.kind === "danywhere_service"
        ? t(`${GOES_TO}.${key}Service`)
        : t(`${GOES_TO}.${key}`, { server: nameAndCountry(server, t)[0] }),
    );
  } else if (to === null || to.kind === "provider") {
    sentences.push(providerSentence(to?.provider ?? null, t, language));
  } else if (to.kind === "server") {
    const country = service(to.server);
    sentences.push(
      country
        ? t(`${GOES_TO}.serviceDoes`, {
            country: countryName(country, language),
          })
        : t(`${GOES_TO}.serverDoes`, { server: phrase(to.server) }),
    );
  } else {
    const country = service(to.server);
    sentences.push(
      country
        ? t(`${GOES_TO}.serviceHandsOn`, {
            country: countryName(country, language),
            provider: phrase(to.provider),
          })
        : t(`${GOES_TO}.serverHandsOn`, {
            server: phrase(to.server),
            provider: phrase(to.provider),
          }),
      ...beyond(to.provider, t),
    );
  }
  if (goes.fallback && goes.fallback.kind === "provider") {
    sentences.push(
      t(`${GOES_TO}.ifItCant`, { recipient: phrase(goes.fallback.provider) }),
      ...beyond(goes.fallback.provider, t),
    );
  }
  return inARow(sentences);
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

/** The sentence on the way of the check of the word lists' names where it
 * goes through a server (`danywhere_core::words_go::TextGoes::name_check_through_server`):
 * the server, and the provider it hands the dictation on to; `null` for
 * the provider from here, which the sentence above names already. */
export const nameCheckSentence = (
  to: TextTo | null,
  t: TFunction,
  language: string,
): string | null => {
  if (to === null) return null;
  const phrase = (recipient: Recipient) =>
    recipientPhrase(recipient, t, language);
  switch (to.kind) {
    case "provider":
      return null;
    case "server":
      return service(to.server)
        ? t(`${GOES_TO}.nameCheckService`, {
            country: countryName(service(to.server)!, language),
          })
        : t(`${GOES_TO}.nameCheckServer`, { server: phrase(to.server) });
    case "server_on_to":
      return inARow([
        service(to.server)
          ? t(`${GOES_TO}.nameCheckServiceOnTo`, {
              country: countryName(service(to.server)!, language),
              provider: phrase(to.provider),
            })
          : t(`${GOES_TO}.nameCheckServerOnTo`, {
              server: phrase(to.server),
              provider: phrase(to.provider),
            }),
        ...beyond(to.provider, t),
      ]);
  }
};

/** The country of DanyWhere's own service where `recipient` is it and its
 * country is filled in (`words_go::SERVICE_COUNTRY`): its sentences name
 * it in words of their own, since its name carries an article in several
 * languages ("al servidor", "au serveur"); `null` for anyone else. */
const service = (recipient: Recipient): string | null =>
  recipient.kind === "danywhere_service" ? recipient.country : null;

/** `line` as a sentence, with a full stop where it has no mark at its end
 * (the tray's lines have none), so another sentence can follow it. */
export const asSentence = (line: string): string =>
  /[.!?。।؟]$/.test(line) ? line : `${line}.`;
