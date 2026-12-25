// DanyWhere: the folded parts of the Post Process page (sidecar qa
// 2026-12-02_2350, V4): a whole section whose title opens it ("Limits"),
// and a row inside a section that opens the rows under it ("Provider" on a
// profile's page, "Exceptions and Window Titles"). Folded by default; open
// by itself where the page's profile has a value of its own in it, or a
// jump goes to one, so nothing a profile changed hides.
import React, { useEffect, useId, useState } from "react";
import { ChevronDown } from "lucide-react";
import { titleWhenCut } from "@/lib/cutText";
import { ownValues, type LayeredSettings } from "@/lib/profileScope";
import { useSettingsStore } from "@/stores/settingsStore";
import { useSettingsScope } from "../profiles/scope/SettingsScope";
import { useSettingJump } from "../profiles/scope/settingJumpStore";
import { useIsHunted } from "@/stores/settingHuntStore";

/** The chevron of a folded part: pointing to the text while folded,
 * down while open. */
const Chevron: React.FC<{ open: boolean }> = ({ open }) => (
  <ChevronDown
    aria-hidden="true"
    className={`size-3.5 shrink-0 motion-safe:transition-transform ${
      open ? "" : "-rotate-90 rtl:rotate-90"
    }`}
  />
);

/** What stands in a folded part, beside its title: cut where the row has no
 * room, and whole when one points at it. */
const Summary: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <span
    data-may-cut=""
    onMouseEnter={(event) => titleWhenCut(event)}
    className="min-w-0 truncate text-xs text-ink-3"
  >
    {children}
  </span>
);

/** Whether the page's profile holds one of `fields` (or an entry of one) as
 * its own, or a jump waits to go to one there; under the defaults, and in a
 * profile too, whether the search looks for one. */
export const useOwnHere = (fields: readonly string[]): boolean => {
  const scope = useSettingsScope();
  const profileId = scope?.kind === "profile" ? scope.id : null;
  const profile = useSettingsStore((s) =>
    profileId === null
      ? undefined
      : (s.settings as unknown as LayeredSettings | null)?.profiles?.find(
          (p) => p.id === profileId,
        ),
  );
  const jump = useSettingJump((s) => s.jump);
  const hunted = useIsHunted(fields);
  if (hunted) return true;
  if (profileId === null) return false;
  const own =
    profile !== undefined &&
    ownValues(profile).some((value) => fields.includes(value.field));
  const jumpHere =
    jump !== null &&
    jump.profileId === profileId &&
    fields.includes(jump.field);
  return own || jumpHere;
};

/** Open or folded: folded at first unless `reason`, and opened by itself
 * whenever `reason` becomes true; the user can fold it again. */
export const useOpenByItself = (reason: boolean): [boolean, () => void] => {
  const [open, setOpen] = useState(reason);
  useEffect(() => {
    if (reason) setOpen(true);
  }, [reason]);
  return [open, () => setOpen((was) => !was)];
};

/** A section like `SettingsGroup` whose title opens and folds it; folded,
 * `summary` beside the title says what is in it. */
export const CollapsibleGroup: React.FC<{
  title: string;
  summary?: React.ReactNode;
  open: boolean;
  onToggle: () => void;
  children: React.ReactNode;
}> = ({ title, summary, open, onToggle, children }) => {
  const id = useId();
  return (
    <div className="space-y-2">
      <div className="flex items-center gap-2 px-4">
        <h2 className="text-xs font-medium text-ink-3 uppercase tracking-wide">
          <button
            type="button"
            aria-expanded={open}
            aria-controls={id}
            onClick={onToggle}
            className="-ms-1 inline-flex cursor-pointer items-center gap-1 rounded px-1 uppercase tracking-wide hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
          >
            <Chevron open={open} />
            {title}
          </button>
        </h2>
        {!open && summary && <Summary>{summary}</Summary>}
      </div>
      {open && (
        <div
          id={id}
          className="bg-background border border-line rounded-lg overflow-visible"
        >
          <div className="divide-y divide-line">{children}</div>
        </div>
      )}
    </div>
  );
};

/** A row inside a section that opens the rows under it; `summary` follows
 * its label in grey. Its rows are siblings of the row, so the section's
 * lines divide them as any other. */
export const DisclosureRow: React.FC<{
  label: string;
  summary?: React.ReactNode;
  open: boolean;
  onToggle: () => void;
  children: React.ReactNode;
}> = ({ label, summary, open, onToggle, children }) => (
  <>
    <button
      type="button"
      aria-expanded={open}
      onClick={onToggle}
      className="flex w-full min-h-10 cursor-pointer items-center gap-2 px-4 py-2 text-start text-sm hover:bg-wash focus:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-logo-primary"
    >
      <Chevron open={open} />
      <span className="shrink-0 font-medium">{label}</span>
      {summary && <Summary>{summary}</Summary>}
    </button>
    {open && children}
  </>
);
