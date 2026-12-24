import React from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import type { CircleSign } from "@/bindings";
import { LabelPill } from "./LabelPill";

/** The name of the state `sign`, as the tray has it beside its icon
 * (`CircleSign::name`), from the same texts. */
export const circleSignText = (sign: CircleSign, t: TFunction): string => {
  switch (sign.kind) {
    case "rest":
      return t("tray.circleAtRest");
    case "named":
      return sign.name;
    case "numbered":
      return t("tray.circleNumbered", { n: sign.number });
    case "unnumbered":
      return t("tray.circleUnnumbered");
  }
};

/**
 * DanyWhere: the compact pill with the state the workflow is in now
 * (`danywhere_core::circle_sign`). A name is a person's own text, so it has
 * its own direction whatever the app's language is.
 */
export const CirclePill: React.FC<{ sign: CircleSign }> = ({ sign }) => {
  const { t } = useTranslation();
  return <LabelPill label={<bdi>{circleSignText(sign, t)}</bdi>} />;
};
