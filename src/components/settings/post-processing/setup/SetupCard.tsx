import React from "react";

/** The setup's card: a suggestion or the connection, set off from the
 * questions around it. DanyWhere (sidecar qa 2026-12-02_2350, V4):
 * `action` puts buttons at the end of the title's line. */
export const SetupCard: React.FC<{
  title: React.ReactNode;
  icon?: React.ReactNode;
  action?: React.ReactNode;
  children?: React.ReactNode;
}> = ({ title, icon, action, children }) => {
  const heading = (
    <p className="m-0 flex min-w-0 items-center gap-2 text-sm font-semibold text-text">
      {icon}
      <span className="min-w-0">{title}</span>
    </p>
  );
  return (
    <div className="space-y-2 rounded-lg border border-line-strong bg-background px-4 py-3 text-start">
      {action ? (
        <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
          {heading}
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            {action}
          </div>
        </div>
      ) : (
        heading
      )}
      {children}
    </div>
  );
};

/** A sentence of a card. */
export const CardLine: React.FC<{
  children: React.ReactNode;
  tone?: "plain" | "quiet" | "warning" | "error" | "done";
}> = ({ children, tone = "plain" }) => {
  const color = {
    plain: "text-ink-2",
    quiet: "text-ink-3",
    warning: "text-warning",
    error: "text-error",
    done: "text-moss",
  }[tone];
  return <p className={`m-0 text-sm text-pretty ${color}`}>{children}</p>;
};
