import { useRef, type KeyboardEvent, type ReactNode } from "react";

interface Option<T extends string> {
  value: T;
  label: ReactNode;
}

interface Props<T extends string> {
  /** Accessible name of the group. */
  label: string;
  options: Option<T>[];
  /** null when no option is chosen (for example, an exact format overrides the presets). */
  value: T | null;
  onChange: (value: T) => void;
  small?: boolean;
}

/**
 * A segmented control with radio-group semantics: one Tab stop, arrow keys
 * (and Home/End) move and select, as the WAI-ARIA radio group pattern asks.
 */
export function Segmented<T extends string>({ label, options, value, onChange, small }: Props<T>) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const current = options.findIndex((o) => o.value === value);
  const tabStop = current >= 0 ? current : 0;

  function move(e: KeyboardEvent, index: number) {
    const last = options.length - 1;
    let next: number | null = null;
    if (e.key === "ArrowRight" || e.key === "ArrowDown") next = index === last ? 0 : index + 1;
    if (e.key === "ArrowLeft" || e.key === "ArrowUp") next = index === 0 ? last : index - 1;
    if (e.key === "Home") next = 0;
    if (e.key === "End") next = last;
    if (next == null) return;
    e.preventDefault();
    onChange(options[next].value);
    refs.current[next]?.focus();
  }

  return (
    <div className={`segmented${small ? " small" : ""}`} role="radiogroup" aria-label={label}>
      {options.map((o, i) => {
        const checked = o.value === value;
        return (
          <button
            key={o.value}
            ref={(el) => {
              refs.current[i] = el;
            }}
            type="button"
            role="radio"
            aria-checked={checked}
            tabIndex={i === tabStop ? 0 : -1}
            className={checked ? "on" : ""}
            onClick={() => onChange(o.value)}
            onKeyDown={(e) => move(e, i)}
          >
            {o.label}
          </button>
        );
      })}
    </div>
  );
}
