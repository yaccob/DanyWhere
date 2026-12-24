import React from "react";
import { X } from "lucide-react";
import { isComposingKeyEvent } from "@/lib/utils/keyboard";

/** DanyWhere: a one-line search field with its sign before the text and a
 * button that clears it after it. Never narrower than its placeholder,
 * which the line of no height before the field measures: the row it stands
 * in breaks instead. Escape clears it, unless something open in front or an
 * input method takes the key. `list`: the field has a list of its values, so a sign for it
 * stands at its end while nothing is typed; `children`: what belongs to the
 * field besides, such as that list. */
export const SearchField: React.FC<{
  value: string;
  onChange: (value: string) => void;
  placeholder: string;
  title: string;
  clearLabel: string;
  invalid?: boolean;
  icon: React.ReactNode;
  className?: string;
  list?: React.ReactNode;
  boxRef?: React.Ref<HTMLDivElement>;
  inputRef?: React.Ref<HTMLInputElement>;
  inputProps?: Omit<
    React.InputHTMLAttributes<HTMLInputElement>,
    "value" | "onChange" | "placeholder" | "title" | "className" | "size"
  >;
  children?: React.ReactNode;
}> = ({
  value,
  onChange,
  placeholder,
  title,
  clearLabel,
  invalid = false,
  icon,
  className = "",
  list,
  boxRef,
  inputRef,
  inputProps = {},
  children,
}) => (
  <div
    ref={boxRef}
    data-room-for={placeholder}
    className={`relative grid min-w-min items-center before:invisible before:col-start-1 before:row-start-1 before:h-0 before:whitespace-pre before:border-x before:ps-7 ${list ? "before:pe-7.5" : "before:pe-2.5"} before:text-sm before:content-[attr(data-room-for)] ${className}`}
  >
    <span className="absolute start-2 text-ink-3 pointer-events-none">
      {icon}
    </span>
    <input
      data-not-a-draft
      type="text"
      aria-label={placeholder}
      spellCheck={false}
      autoComplete="off"
      {...inputProps}
      ref={inputRef}
      // The wrapper gives the width, not the field's twenty letters.
      size={1}
      value={value}
      onChange={(event) => onChange(event.target.value)}
      onKeyDown={(event) => {
        inputProps.onKeyDown?.(event);
        if (event.defaultPrevented || isComposingKeyEvent(event.nativeEvent))
          return;
        if (event.key === "Escape" && value.length > 0) {
          event.preventDefault();
          onChange("");
        }
      }}
      placeholder={placeholder}
      title={title}
      aria-invalid={invalid || undefined}
      className={`col-start-1 row-start-1 w-full min-w-0 ps-7 ${value.length > 0 || list ? "pe-7" : "pe-2"} py-1.5 text-sm bg-wash border rounded-md transition-colors focus:outline-none ${
        invalid
          ? "border-error focus:border-error"
          : "border-line-strong hover:border-logo-primary focus:border-logo-primary"
      }`}
    />
    {value.length > 0 ? (
      <button
        type="button"
        onClick={() => onChange("")}
        title={clearLabel}
        aria-label={clearLabel}
        className="absolute end-1.5 p-0.5 rounded text-ink-3 hover:text-logo-primary cursor-pointer"
      >
        <X width={14} height={14} />
      </button>
    ) : (
      list && (
        <span className="absolute end-2 text-ink-3 pointer-events-none">
          {list}
        </span>
      )
    )}
    {children}
  </div>
);
