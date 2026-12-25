/**
 * DanyWhere: the way to a setting of a profile's values as a text names it,
 * "Workflow › Defaults … › Recording › Overlay": the names the settings show
 * on that way, from the tables the pages themselves are drawn from
 * (`profileFields.ts`, `defaultsTable.ts`), so a setting that moves takes the
 * ways to it along. No text names such a way by itself.
 */
import { DEFAULTS_ROWS } from "@/components/settings/workflow/defaultsTable";
import { areaLabelKey, pageLabelKey } from "./navigation";
import { PROFILE_FIELDS, type ProfileFieldName } from "./profileFields";

type Text = (key: string) => string;

const namesTo = (field: ProfileFieldName, t: Text): string[] => {
  const { page, label } = PROFILE_FIELDS[field];
  const row =
    page === "workflow"
      ? DEFAULTS_ROWS.find((row) => row.field === field && !row.workflow)
      : undefined;
  return [
    t(pageLabelKey(page)),
    ...(row
      ? [
          t("settings.workflow.bar.defaults"),
          t(`settings.workflow.defaults.tabs.${row.tab}`),
        ]
      : []),
    t(
      row?.ownLabel
        ? `settings.workflow.defaults.labels.${row.ownLabel}`
        : label,
    ),
  ];
};

/** The way to `field` from its page on, which the defaults and each profile
 * have. */
export const settingPath = (field: ProfileFieldName, t: Text): string =>
  namesTo(field, t).join(" › ");

/** The way to `field` in the defaults, from the sidebar on. */
export const settingPathInDefaults = (
  field: ProfileFieldName,
  t: Text,
): string => [t(areaLabelKey("defaults")), ...namesTo(field, t)].join(" › ");
