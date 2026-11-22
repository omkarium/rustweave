// SPDX-License-Identifier: MIT OR Apache-2.0

import {
  useRef,
  type ChangeEvent,
  type KeyboardEvent,
  type UIEvent,
} from "react";

type CodeAreaProps = {
  value: string;
  onChange: (value: string) => void;
  label: string;
  placeholder?: string;
  wrap?: boolean;
};

export function CodeArea({
  value,
  onChange,
  label,
  placeholder,
  wrap = false,
}: CodeAreaProps) {
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const gutterRef = useRef<HTMLDivElement>(null);
  const lineCount = Math.max(1, value.split("\n").length);

  const syncScroll = (event: UIEvent<HTMLTextAreaElement>) => {
    if (gutterRef.current) {
      gutterRef.current.scrollTop = event.currentTarget.scrollTop;
    }
  };

  const handleChange = (event: ChangeEvent<HTMLTextAreaElement>) => {
    onChange(event.target.value);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key !== "Tab") {
      return;
    }

    event.preventDefault();
    const textarea = event.currentTarget;
    const start = textarea.selectionStart;
    const end = textarea.selectionEnd;

    if (event.shiftKey) {
      const lineStart = value.lastIndexOf("\n", start - 1) + 1;
      const indent = value.slice(lineStart, start);
      const removable = indent.endsWith("  ")
        ? 2
        : indent.endsWith(" ")
          ? 1
          : 0;
      if (removable === 0) {
        return;
      }
      const next = value.slice(0, start - removable) + value.slice(start);
      onChange(next);
      requestAnimationFrame(() => {
        textarea.selectionStart = textarea.selectionEnd = start - removable;
      });
      return;
    }

    const next = value.slice(0, start) + "  " + value.slice(end);
    onChange(next);
    requestAnimationFrame(() => {
      textarea.selectionStart = textarea.selectionEnd = start + 2;
    });
  };

  return (
    <div className={`code-area${wrap ? " code-area-wrap" : ""}`}>
      {!wrap && (
        <div className="code-gutter" ref={gutterRef} aria-hidden="true">
          {Array.from({ length: lineCount }, (_, index) => (
            <div key={index}>{index + 1}</div>
          ))}
        </div>
      )}
      <textarea
        ref={textareaRef}
        className={`code-input${wrap ? " code-input-wrap" : ""}`}
        value={value}
        onChange={handleChange}
        onKeyDown={handleKeyDown}
        onScroll={syncScroll}
        aria-label={label}
        placeholder={placeholder}
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        autoComplete="off"
        wrap={wrap ? "soft" : "off"}
      />
    </div>
  );
}
