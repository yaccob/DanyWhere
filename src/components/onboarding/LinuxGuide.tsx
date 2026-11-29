import React from "react";
import { Trans } from "react-i18next";
import { ExternalLink } from "lucide-react";
import { useShowManualPage } from "@/hooks/useOpenManual";
import { MANUAL_PAGES } from "@/lib/manual";
import { TextLink } from "../ui/TextLink";

/** Linux footer hint linking the setup guide; shortcuts and pasting vary by
 * desktop. DanyWhere: the guide is its own manual's Linux chapter, on the
 * manual's website, since the onboarding has no manual page to show it on. */
export const LinuxGuide: React.FC<{
  i18nKey: "onboarding.linux.tryIt" | "onboarding.linux.done";
}> = ({ i18nKey }) => (
  <Trans i18nKey={i18nKey} components={{ guide: <GuideLink /> }} />
);

const GuideLink: React.FC<{ children?: React.ReactNode }> = ({ children }) => {
  const showManualPage = useShowManualPage();
  return (
    <TextLink
      className="inline-flex items-center gap-[3px]"
      onClick={() => showManualPage(MANUAL_PAGES.linuxSetup)}
    >
      {children}
      <ExternalLink className="size-[11px]" aria-hidden="true" />
    </TextLink>
  );
};
