import React from "react";
import type { TFunction } from "i18next";
import { Cloud, CloudOff, CloudUpload } from "lucide-react";
import type { ServerSign as Sign } from "@/bindings";
import { reasonLabel } from "@/lib/serverNeeded";
import { asSentence, inARow } from "@/lib/whereTextGoes";

/**
 * What the sign says, in the tray's own words for that place, so the
 * overlay, the tray and the footer say the same; that part of the
 * dictation went to a server once this computer took it over, or while
 * the rest waits.
 */
export const serverSignText = (sign: Sign, t: TFunction): string => {
  switch (sign.kind) {
    case "danywhere_server":
      return t("tray.dictationOnDanywhereServer");
    case "server":
      return t("tray.serverTranscribes", { server: sign.name });
    case "partly_sent":
      return sign.to.kind === "danywhere_server"
        ? t("overlay.danywhereServerPartlySent")
        : t("overlay.serverPartlySent", { server: sign.to.name });
    case "waiting": {
      const waits = t("tray.waitsInHistory", {
        reason: reasonLabel(t, sign.reason),
      });
      return sign.sent ? `${waits}. ${t("overlay.partAlreadySent")}` : waits;
    }
  }
};

/**
 * DanyWhere: the dictation's audio goes to a server
 * (`danywhere_core::server_sign`): Lucide's cloud, drawn 14 × 14 by CSS with
 * the stroke of the overlay's other glyphs, last in the pill's segment. A
 * cloud rather than a server rack: at 14px it reads at a glance as "not on
 * this computer", where a rack's lines blur into a box. Crossed out
 * (`cloud-off`) while the server can't take the recording, which then waits
 * in History. With an arrow up (`cloud-upload`) once part of the audio
 * went to the server and this computer took the dictation over: what went
 * out stays said until the dictation ends. Its tooltip and accessible name
 * are the tray's line for that place, or say what went out, and, where the
 * server gets the dictation's text too (`textToo`, `TextSign.tsx`), that it
 * does and what for: audio and text to the same server, one cloud. This
 * computer transcribing what never left shows nothing.
 */
export const ServerSignGlyph: React.FC<{
  sign: Sign;
  textToo?: string;
  t: TFunction;
}> = ({ sign, textToo = "", t }) => {
  const said = serverSignText(sign, t);
  const text = textToo ? inARow([asSentence(said), textToo]) : said;
  const look =
    sign.kind === "waiting" ? "off" : sign.kind === "partly_sent" ? "sent" : "";
  const Glyph =
    look === "off" ? CloudOff : look === "sent" ? CloudUpload : Cloud;
  return (
    <span className={`ssrv ${look}`} role="img" aria-label={text} title={text}>
      <Glyph className="ssrv-glyph" strokeWidth={2.4} aria-hidden="true" />
    </span>
  );
};
