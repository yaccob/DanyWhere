import React from "react";

interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?:
    | "primary"
    | "primary-soft"
    | "secondary"
    | "outline"
    | "warning"
    | "danger"
    | "danger-ghost"
    | "ghost";
  size?: "sm" | "md" | "lg";
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  (
    { children, className = "", variant = "primary", size = "md", ...props },
    ref,
  ) => {
    // DanyWhere: the ring of the app's other buttons, only where the keyboard
    // is, not after a click. A button filled with a colour stands off it.
    // `outline-hidden` keeps the system's own ring in Windows' contrast
    // themes, which draw no other.
    const baseClasses =
      "font-medium rounded-lg border focus:outline-hidden focus-visible:ring-2 focus-visible:ring-logo-primary transition-colors disabled:opacity-50 disabled:cursor-not-allowed cursor-pointer";

    const variantClasses = {
      primary:
        "text-on-accent bg-background-ui border-background-ui hover:bg-background-ui/80 hover:border-background-ui/80 focus-visible:ring-offset-2 focus-visible:ring-offset-background",
      "primary-soft":
        "text-text bg-logo-primary/20 border-transparent hover:bg-logo-primary/20 focus-visible:ring-offset-2 focus-visible:ring-offset-background",
      secondary:
        "bg-wash border-line hover:bg-logo-primary/20 hover:border-logo-primary",
      // For screens where secondary's grey fill reads as disabled (onboarding)
      outline: "text-text bg-background border-line-strong hover:border-plum",
      // Secondary's neutral resting look, but hovering uses the semantic
      // --color-warning token (theme.css) instead of the pink accent — for
      // buttons sitting on warning surfaces like SecureInputWarning
      warning:
        "text-text bg-wash border-line hover:bg-warning-wash hover:border-warning",
      danger:
        "text-background bg-error border-error hover:bg-error/80 hover:border-error/80 focus-visible:ring-offset-2 focus-visible:ring-offset-background",
      "danger-ghost": "text-error border-transparent hover:bg-error-wash",
      ghost:
        "text-current border-transparent hover:bg-wash hover:border-logo-primary",
    };

    const sizeClasses = {
      sm: "px-2 py-1 text-xs",
      md: "px-4 py-[5px] text-sm",
      lg: "px-4 py-2 text-base",
    };

    return (
      <button
        ref={ref}
        className={`${baseClasses} ${variantClasses[variant]} ${sizeClasses[size]} ${className}`}
        {...props}
      >
        {children}
      </button>
    );
  },
);
Button.displayName = "Button";
