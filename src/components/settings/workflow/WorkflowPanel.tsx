import React from "react";
import { useTranslation } from "react-i18next";
import { leaveField } from "@/lib/fieldSaves";
import { Dialog } from "../../ui/Dialog";
import { FloatingMenus } from "../../ui/Dropdown";
import type { Message } from "./useWorkflowChanges";
import { Said } from "./WorkflowMessages";

/**
 * DanyWhere: what a button above the diagram opens (`WorkflowBar`), over
 * the page, so that nothing on it moves. A field in it is left before it
 * closes, by whatever closes it, so that what is typed there is stored, and
 * a list opened in it lies over the window. What came of a change made in
 * it is said at its foot; closed, the page says it (`WorkflowMessages`).
 */
export const WorkflowPanel: React.FC<{
  title: string;
  onClose: () => void;
  message: Message | null;
  drawing: boolean;
  /** For what is high and changes its height: as high as the window lets
   * it be, so that it doesn't jump. */
  large?: boolean;
  /** For a list that grows shorter as one types: one height throughout. */
  list?: boolean;
  /** What takes the focus as it opens, else the window itself. */
  initialFocusRef?: React.RefObject<HTMLElement>;
  children: React.ReactNode;
}> = ({
  title,
  onClose,
  message,
  drawing,
  large = false,
  list = false,
  initialFocusRef,
  children,
}) => {
  const { t } = useTranslation();
  return (
    <Dialog
      open
      title={title}
      closeLabel={t("settings.workflow.edit.close")}
      onOpenChange={(open) => {
        if (open) return;
        leaveField();
        onClose();
      }}
      closeOnNavigation
      contentFades={false}
      initialFocusRef={initialFocusRef}
      className={
        large
          ? "h-[42rem] sm:max-w-3xl"
          : list
            ? "h-[34rem] sm:max-w-xl"
            : "sm:max-w-xl"
      }
      contentClassName="flex-1"
      footer={
        message ? (
          <div className="min-w-0 flex-1">
            <Said message={message} drawing={drawing} />
          </div>
        ) : undefined
      }
    >
      <FloatingMenus.Provider value={true}>{children}</FloatingMenus.Provider>
    </Dialog>
  );
};
