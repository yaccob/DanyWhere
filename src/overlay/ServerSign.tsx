import React from "react";
import type { TFunction } from "i18next";
import { Cloud, CloudOff } from "lucide-react";
import type { ServerSign as Sign } from "@/bindings";

/**
 * What the sign says, in the tray's own words for that place, so the
 * overlay, the tray and the footer say the same.
 */
export const serverSignText = (sign: Sign, t: TFunction): string => {
  switch (sign.kind) {
    case "danywhere_server":
      return t("tray.dictationOnDanywhereServer");
    case "server":
      return t("tray.serverTranscribes", { server: sign.name });
    case "waiting":
      switch (sign.why) {
        case "not_connected":
          return t("tray.serverNotConnectedNoFiles");
        case "signed_out":
          return t("tray.signedOutNoFiles");
        case "not_unlocked":
          return t("tray.notUnlockedNoFiles");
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
 * in History. Its tooltip and accessible name are the tray's line for that
 * place. This computer transcribing shows nothing.
 */
export const ServerSignGlyph: React.FC<{ sign: Sign; t: TFunction }> = ({
  sign,
  t,
}) => {
  const text = serverSignText(sign, t);
  const waiting = sign.kind === "waiting";
  const Glyph = waiting ? CloudOff : Cloud;
  return (
    <span
      className={`ssrv ${waiting ? "off" : ""}`}
      role="img"
      aria-label={text}
      title={text}
    >
      <Glyph className="ssrv-glyph" strokeWidth={2.4} aria-hidden="true" />
    </span>
  );
};
