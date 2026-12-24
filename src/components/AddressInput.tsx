import { useEffect, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { Clock, Star } from "lucide-react";
import { api, type Suggestion } from "../lib/api";
import { host } from "../lib/format";
import { t } from "../i18n";

interface Props {
  value: string;
  onChange: (value: string) => void;
  /** A suggestion was chosen: open it. */
  onPick: (url: string) => void;
  /** The list opened or closed. A page in a tab draws above the list, so the view hides it meanwhile. */
  onOpenChange: (open: boolean) => void;
  inputRef: RefObject<HTMLInputElement | null>;
}

/**
 * The address bar, with suggestions from bookmarks and history as the user
 * types (ARIA 1.2 combobox with a list popup). Enter without a chosen
 * suggestion submits the form around it.
 */
export function AddressInput({ value, onChange, onPick, onOpenChange, inputRef }: Props) {
  const [items, setItems] = useState<Suggestion[]>([]);
  const [active, setActive] = useState(-1);
  const [typing, setTyping] = useState(false);
  const request = useRef(0);
  const open = typing && items.length > 0;

  useEffect(() => onOpenChange(open), [open, onOpenChange]);

  // Ask for suggestions shortly after typing stops.
  useEffect(() => {
    if (!typing || !value.trim()) {
      setItems([]);
      return;
    }
    const id = ++request.current;
    const timer = window.setTimeout(() => {
      api
        .placesSuggest(value)
        .then((found) => {
          if (id !== request.current) return;
          setItems(found);
          setActive(-1);
        })
        .catch(() => setItems([]));
    }, 80);
    return () => window.clearTimeout(timer);
  }, [value, typing]);

  function close() {
    setTyping(false);
    setActive(-1);
  }

  function pick(s: Suggestion) {
    onChange(s.url);
    close();
    onPick(s.url);
  }

  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (!open) {
        setTyping(true);
        return;
      }
      e.preventDefault();
      const last = items.length - 1;
      setActive((i) => (e.key === "ArrowDown" ? (i >= last ? 0 : i + 1) : i <= 0 ? last : i - 1));
    } else if (e.key === "Enter" && open && active >= 0) {
      e.preventDefault();
      pick(items[active]);
    } else if (e.key === "Escape" && open) {
      e.preventDefault();
      close();
    } else if (e.key === "Enter") {
      close();
    }
  }

  return (
    <div className="address">
      <label className="sr-only" htmlFor="address">{t("Address or search")}</label>
      <input
        id="address"
        ref={inputRef}
        type="text"
        role="combobox"
        aria-expanded={open}
        aria-controls="address-suggestions"
        aria-autocomplete="list"
        aria-activedescendant={open && active >= 0 ? `suggestion-${active}` : undefined}
        spellCheck={false}
        autoComplete="off"
        placeholder={t("Search or type an address")}
        value={value}
        onChange={(e) => {
          onChange(e.target.value);
          setTyping(true);
        }}
        onKeyDown={onKeyDown}
        onFocus={(e) => e.currentTarget.select()}
        onBlur={close}
      />
      <ul id="address-suggestions" role="listbox" aria-label={t("Suggestions")} className="suggestions" hidden={!open}>
        {open &&
          items.map((s, i) => (
            <li
              key={s.url}
              id={`suggestion-${i}`}
              role="option"
              aria-selected={i === active}
              className={i === active ? "on" : ""}
              // Keep focus in the input; the click picks it.
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => pick(s)}
              onMouseMove={() => setActive(i)}
            >
              {s.bookmarked ? <Star size={14} aria-hidden className="star-on" /> : <Clock size={14} aria-hidden />}
              <span className="s-title">{s.title || host(s.url)}</span>
              <span className="muted small s-url">{s.url}</span>
              {s.bookmarked && <span className="sr-only">{t(", bookmarked")}</span>}
            </li>
          ))}
      </ul>
    </div>
  );
}
