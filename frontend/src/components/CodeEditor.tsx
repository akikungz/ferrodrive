import { useMemo, useRef, useState } from 'react';
import {
  detectLanguage,
  highlightCode,
  languageLabel,
} from '../utils/syntaxHighlight';

interface CodeEditorProps {
  value: string;
  filename: string;
  extension?: string;
  readOnly?: boolean;
  onChange?: (next: string) => void;
  ariaLabel?: string;
}

export function CodeEditor({
  value,
  filename,
  extension = '',
  readOnly = false,
  onChange,
  ariaLabel = 'File editor',
}: CodeEditorProps) {
  const gutterRef = useRef<HTMLDivElement>(null);
  const highlightRef = useRef<HTMLPreElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const [cursor, setCursor] = useState({ line: 1, col: 1 });

  const lang = useMemo(
    () => detectLanguage(filename, extension),
    [filename, extension]
  );
  const highlightedHtml = useMemo(
    () => highlightCode(value, lang),
    [value, lang]
  );
  const lineCount = useMemo(() => {
    let count = 1;
    for (let i = 0; i < value.length; i++) {
      if (value.charCodeAt(i) === 10) count++;
    }
    return count;
  }, [value]);

  const gutterWidthCh = Math.max(3, String(lineCount).length + 1.5);

  const syncScroll = (target: HTMLElement) => {
    if (gutterRef.current) {
      gutterRef.current.scrollTop = target.scrollTop;
    }
    if (highlightRef.current) {
      highlightRef.current.scrollTop = target.scrollTop;
      highlightRef.current.scrollLeft = target.scrollLeft;
    }
  };

  const updateCursor = (el: HTMLTextAreaElement) => {
    const pos = el.selectionStart ?? 0;
    let line = 1;
    let lastNewline = -1;
    for (let i = 0; i < pos; i++) {
      if (value.charCodeAt(i) === 10) {
        line++;
        lastNewline = i;
      }
    }
    setCursor({ line, col: pos - lastNewline });
  };

  const lineNumbersText = useMemo(() => {
    const arr = new Array<string>(lineCount);
    for (let i = 0; i < lineCount; i++) arr[i] = String(i + 1);
    return arr.join('\n');
  }, [lineCount]);

  // Extra trailing newline ensures pre height matches textarea when value ends with \n
  const renderedHtml = highlightedHtml + (value.endsWith('\n') ? ' ' : '');

  return (
    <div className="flex flex-col w-full rounded-lg border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950 overflow-hidden">
      <div
        className={`relative flex w-full overflow-hidden ${
          readOnly ? 'h-[70vh] max-h-[72vh]' : 'h-[62vh] min-h-[320px]'
        }`}
      >
        {/* Line number gutter */}
        <div
          ref={gutterRef}
          aria-hidden="true"
          style={{ width: `${gutterWidthCh}ch` }}
          className="shrink-0 overflow-hidden select-none border-r border-zinc-200 dark:border-zinc-800/80 bg-zinc-100/80 dark:bg-zinc-900/60 text-right font-mono text-[13px] leading-[1.6] tabular-nums text-zinc-400 dark:text-zinc-500 py-3 pr-2.5 pl-1.5 whitespace-pre"
        >
          {lineNumbersText}
        </div>

        {/* Highlighted layer + optional transparent editable textarea */}
        <div className="relative flex-1 min-w-0 h-full overflow-hidden">
          {readOnly ? (
            <pre
              ref={highlightRef}
              onScroll={(e) => syncScroll(e.currentTarget)}
              className="code-surface w-full h-full overflow-auto m-0 py-3 px-3.5 font-mono text-[13px] leading-[1.6] whitespace-pre text-zinc-900 dark:text-zinc-100"
              dangerouslySetInnerHTML={{ __html: renderedHtml }}
            />
          ) : (
            <>
              <pre
                ref={highlightRef}
                aria-hidden="true"
                className="code-surface pointer-events-none w-full h-full overflow-hidden m-0 py-3 px-3.5 font-mono text-[13px] leading-[1.6] whitespace-pre text-zinc-900 dark:text-zinc-100"
                dangerouslySetInnerHTML={{ __html: renderedHtml }}
              />
              <textarea
                ref={textareaRef}
                value={value}
                onChange={(e) => {
                  onChange?.(e.target.value);
                  requestAnimationFrame(() => {
                    if (textareaRef.current) updateCursor(textareaRef.current);
                  });
                }}
                onScroll={(e) => syncScroll(e.currentTarget)}
                onClick={(e) => updateCursor(e.currentTarget)}
                onKeyUp={(e) => updateCursor(e.currentTarget)}
                onKeyDown={(e) => {
                  if (e.key === 'Tab') {
                    e.preventDefault();
                    const el = e.currentTarget;
                    const start = el.selectionStart;
                    const end = el.selectionEnd;
                    const next = `${value.slice(0, start)}  ${value.slice(end)}`;
                    onChange?.(next);
                    requestAnimationFrame(() => {
                      el.selectionStart = start + 2;
                      el.selectionEnd = start + 2;
                      updateCursor(el);
                    });
                  }
                }}
                spellCheck={false}
                autoCapitalize="off"
                autoComplete="off"
                autoCorrect="off"
                aria-label={ariaLabel}
                className="code-surface absolute inset-0 w-full h-full m-0 py-3 px-3.5 font-mono text-[13px] leading-[1.6] whitespace-pre resize-none overflow-auto bg-transparent text-transparent caret-zinc-900 dark:caret-zinc-100 selection:bg-blue-500/25 focus:outline-none"
              />
            </>
          )}
        </div>
      </div>

      {/* Subtle footer bar */}
      <div className="px-3 py-1.5 border-t border-zinc-200 dark:border-zinc-800/80 bg-zinc-100/70 dark:bg-zinc-900/60 text-[11px] text-zinc-500 dark:text-zinc-400 flex items-center justify-between gap-2 tabular-nums">
        <div className="flex items-center gap-3">
          <span>{languageLabel(lang)}</span>
          <span>
            {lineCount} {lineCount === 1 ? 'line' : 'lines'}
          </span>
          {!readOnly && (
            <span>
              Ln {cursor.line}, Col {cursor.col}
            </span>
          )}
        </div>
        {!readOnly && (
          <span className="hidden sm:inline">Ctrl/Cmd+S to save · Tab inserts 2 spaces</span>
        )}
      </div>
    </div>
  );
}
