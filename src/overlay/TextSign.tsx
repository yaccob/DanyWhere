import React from "react";
import type { TFunction } from "i18next";
import { Send } from "lucide-react";
import type { Receiver, Recipient, TextSign } from "@/bindings";
import { countryName, inARow, recipientPhrase } from "@/lib/whereTextGoes";

const KEYS = "overlay.textSign";

/** DanyWhere's own service as a sentence names it: with its country where
 * that is filled in. */
const serviceCountry = (recipient: Recipient): string | null | undefined =>
  recipient.kind === "danywhere_service" ? recipient.country : undefined;

/** How a sentence names `recipient` on its own, after "Receiver:": its name
 * with its country where it is known ("OpenAI (United States)"). */
export const receiverName = (
  recipient: Recipient,
  t: TFunction,
  language: string,
): string => {
  const country = serviceCountry(recipient);
  if (country !== undefined) {
    return country
      ? t(`${KEYS}.serviceName`, {
          country: countryName(country, language),
        })
      : t(`${KEYS}.serviceShort`);
  }
  return recipientPhrase(recipient, t, language);
};

/** The short name ➤ shows behind it: a provider's name, the host of an
 * address of one's own, a server's name, "DanyWhere" for its own service. */
export const shortName = (recipient: Recipient, t: TFunction): string => {
  switch (recipient.kind) {
    case "provider":
      return recipient.name;
    case "own_address":
      return recipient.host;
    case "danywhere_service":
      return t(`${KEYS}.serviceShort`);
    case "server":
      return recipient.name;
  }
};

/** "The text goes to … for …", for `recipient` and `purpose`, with the
 * service's own words where it is DanyWhere's (its name carries an article
 * in several languages). */
const goesTo = (
  recipient: Recipient,
  purpose: "post_processing" | "name_check",
  t: TFunction,
  language: string,
): string => {
  // The check asks only where a word resembles a word list's term, which
  // the transcript shows at the end: until then the text may go.
  const key =
    purpose === "post_processing" ? "postProcessing" : "mayCheckNames";
  const country = serviceCountry(recipient);
  if (country) {
    return t(`${KEYS}.${key}Service`, {
      country: countryName(country, language),
    });
  }
  return t(`${KEYS}.${key}`, {
    recipient: receiverName(recipient, t, language),
  });
};

/** "It goes by way of …", for the server `via`. */
const byWayOf = (via: Recipient, t: TFunction, language: string): string => {
  const country = serviceCountry(via);
  return country
    ? t(`${KEYS}.viaService`, { country: countryName(country, language) })
    : t(`${KEYS}.via`, { server: receiverName(via, t, language) });
};

/**
 * What ➤ says, pointed at or read by a screen reader: whom the text goes
 * to, with the country, and what for; the server it goes by; and, at the
 * way back, that the server didn't post-process.
 */
export const textSignSentence = (
  sign: TextSign,
  t: TFunction,
  language: string,
): string => {
  const sent = sign.sent;
  if (!sent) return "";
  return inARow([
    ...(sent.fallback ? [t(`${KEYS}.fallback`)] : []),
    goesTo(sent.receiver.to, sent.purpose, t, language),
    ...(sent.receiver.via ? [byWayOf(sent.receiver.via, t, language)] : []),
  ]);
};

/** What the cloud's sentence adds where the server that gets the audio
 * gets the text too; empty where it doesn't. */
export const withAudioSentence = (sign: TextSign, t: TFunction): string =>
  sign.with_audio
    ? t(
        sign.with_audio === "post_processing"
          ? `${KEYS}.withAudio.postProcessing`
          : `${KEYS}.withAudio.mayCheckNames`,
      )
    : "";

/** The sentence the signs of what goes along with the text (earlier
 * dictations, the selected text, the collected pieces) add while they go
 * along: whom they go to, or that they stay on this computer. */
export const alongSentence = (
  along: Receiver | null,
  t: TFunction,
  language: string,
): string => {
  if (!along) return t(`${KEYS}.alongHere`);
  const recipient = receiverName(along.to, t, language);
  return along.via
    ? t(`${KEYS}.alongVia`, {
        recipient,
        server: receiverName(along.via, t, language),
      })
    : t(`${KEYS}.along`, { recipient });
};

/**
 * DanyWhere: the dictation's text goes to somebody else than the server
 * that gets its audio (`danywhere_core::words_go::sign`): Lucide's paper
 * plane ("send"), drawn 14 × 14 by CSS like the cloud, with the receiver's
 * name behind it as long as it fits (`overlayProfile.ts`: the name gives
 * way first of all, the plane second to last). Its tooltip and accessible
 * name are one sentence with the name, the country and the purpose; the
 * name inside is the image's, which a screen reader doesn't read apart.
 */
export const TextSignGlyph: React.FC<{
  sign: TextSign;
  named: boolean;
  nameMax?: number;
  t: TFunction;
  language: string;
}> = ({ sign, named, nameMax, t, language }) => {
  if (!sign.sent) return null;
  const text = textSignSentence(sign, t, language);
  return (
    <span className="splane" role="img" aria-label={text} title={text}>
      <Send className="splane-glyph" strokeWidth={2.4} aria-hidden="true" />
      {named && (
        <span
          className="splane-name"
          // A Latin name in a right-to-left pill is cut at its end.
          dir="auto"
          style={nameMax !== undefined ? { maxWidth: nameMax } : undefined}
        >
          {shortName(sign.sent.receiver.to, t)}
        </span>
      )}
    </span>
  );
};
