export type SyntaxLanguage =
  | 'markdown'
  | 'json'
  | 'yaml'
  | 'toml'
  | 'html'
  | 'css'
  | 'javascript'
  | 'rust'
  | 'go'
  | 'python'
  | 'shell'
  | 'sql'
  | 'c'
  | 'plain';

const LANG_LABELS: Record<SyntaxLanguage, string> = {
  markdown: 'Markdown',
  json: 'JSON',
  yaml: 'YAML',
  toml: 'TOML / Config',
  html: 'HTML / XML',
  css: 'CSS',
  javascript: 'JS / TS',
  rust: 'Rust',
  go: 'Go',
  python: 'Python',
  shell: 'Shell',
  sql: 'SQL',
  c: 'C / C++ / Java',
  plain: 'Plain Text',
};

export function languageLabel(lang: SyntaxLanguage): string {
  return LANG_LABELS[lang];
}

export function detectLanguage(filename: string, extension = ''): SyntaxLanguage {
  const lowerName = filename.toLowerCase();
  if (lowerName === 'dockerfile' || lowerName.endsWith('.dockerfile')) return 'shell';
  if (lowerName.startsWith('.env') || lowerName === '.gitignore') return 'toml';

  const ext = (extension || lowerName.split('.').pop() || '').toLowerCase();
  switch (ext) {
    case 'md':
    case 'markdown':
      return 'markdown';
    case 'json':
      return 'json';
    case 'yaml':
    case 'yml':
      return 'yaml';
    case 'toml':
    case 'ini':
    case 'conf':
    case 'cfg':
    case 'env':
      return 'toml';
    case 'html':
    case 'htm':
    case 'xml':
    case 'svg':
    case 'xhtml':
      return 'html';
    case 'css':
    case 'scss':
      return 'css';
    case 'js':
    case 'mjs':
    case 'jsx':
    case 'ts':
    case 'tsx':
      return 'javascript';
    case 'rs':
      return 'rust';
    case 'go':
      return 'go';
    case 'py':
      return 'python';
    case 'sh':
    case 'bash':
    case 'zsh':
      return 'shell';
    case 'sql':
      return 'sql';
    case 'c':
    case 'cpp':
    case 'h':
    case 'hpp':
    case 'java':
      return 'c';
    default:
      return 'plain';
  }
}

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

function span(cls: string, text: string): string {
  return `<span class="tok-${cls}">${escapeHtml(text)}</span>`;
}

function highlightWithPattern(
  code: string,
  pattern: RegExp,
  classify: (match: RegExpExecArray) => string | null
): string {
  let out = '';
  let lastIndex = 0;
  pattern.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = pattern.exec(code)) !== null) {
    if (m.index > lastIndex) {
      out += escapeHtml(code.slice(lastIndex, m.index));
    }
    const cls = classify(m);
    out += cls ? span(cls, m[0]) : escapeHtml(m[0]);
    lastIndex = m.index + m[0].length;
    if (m[0].length === 0) {
      pattern.lastIndex++;
    }
  }
  if (lastIndex < code.length) {
    out += escapeHtml(code.slice(lastIndex));
  }
  return out;
}

function highlightMarkdown(code: string): string {
  const lines = code.split('\n');
  let inFence = false;
  return lines
    .map((line) => {
      if (/^\s*```/.test(line)) {
        inFence = !inFence;
        return span('comment', line);
      }
      if (inFence) {
        return span('string', line);
      }
      if (/^#{1,6}\s/.test(line)) {
        return span('heading', line);
      }
      // Inline code, bold, italic, and links in single pass
      return highlightWithPattern(
        line,
        /(`[^`]+`|\*\*[^*]+\*\*|^\s*[-*+]\s|^\s*>\s?|\[[^\]]+\]\([^)]+\))/g,
        (m) => {
          const t = m[0];
          if (t.startsWith('`')) return 'string';
          if (t.startsWith('**')) return 'keyword';
          if (t.startsWith('[')) return 'key';
          if (/^\s*[-*+]\s/.test(t) || /^\s*>/.test(t)) return 'number';
          return null;
        }
      );
    })
    .join('\n');
}

function highlightJson(code: string): string {
  return highlightWithPattern(
    code,
    /("(?:\\.|[^"\\])*"(?=\s*:)|"(?:\\.|[^"\\])*"|\b(?:true|false|null)\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)/g,
    (m) => {
      const t = m[0];
      if (t.startsWith('"')) {
        // Check if followed by colon (property key)
        const after = code.slice(m.index + t.length);
        return /^\s*:/.test(after) ? 'key' : 'string';
      }
      if (t === 'true' || t === 'false' || t === 'null') return 'keyword';
      return 'number';
    }
  );
}

function highlightYaml(code: string): string {
  return code
    .split('\n')
    .map((line) => {
      const keyMatch = line.match(/^(\s*-?\s*)([A-Za-z0-9_.-]+)(\s*:)(\s*)(.*)$/);
      if (keyMatch && !keyMatch[1].includes('#')) {
        const [, indent, key, colon, space, rest] = keyMatch;
        const restHighlighted = rest ? highlightYamlValue(rest) : '';
        return `${escapeHtml(indent)}${span('key', key)}${escapeHtml(colon)}${escapeHtml(space)}${restHighlighted}`;
      }
      return highlightYamlValue(line);
    })
    .join('\n');
}

function highlightYamlValue(text: string): string {
  return highlightWithPattern(
    text,
    /(#.*$|"(?:\\.|[^"\\])*"|'(?:''|[^'])*'|\b(?:true|false|null|yes|no)\b|-?\d+(?:\.\d+)?\b)/g,
    (m) => {
      const t = m[0];
      if (t.startsWith('#')) return 'comment';
      if (t.startsWith('"') || t.startsWith("'")) return 'string';
      if (/^(?:true|false|null|yes|no)$/.test(t)) return 'keyword';
      return 'number';
    }
  );
}

function highlightToml(code: string): string {
  return code
    .split('\n')
    .map((line) => {
      if (/^\s*\[/.test(line) && /\]\s*(?:#.*)?$/.test(line)) {
        return highlightWithPattern(line, /(#.*$|\[[^\]]+\])/g, (m) =>
          m[0].startsWith('#') ? 'comment' : 'heading'
        );
      }
      const kv = line.match(/^(\s*)([A-Za-z0-9_.-]+)(\s*=\s*)(.*)$/);
      if (kv && !kv[1].includes('#')) {
        const [, indent, key, eq, rest] = kv;
        return `${escapeHtml(indent)}${span('key', key)}${escapeHtml(eq)}${highlightYamlValue(rest)}`;
      }
      return highlightYamlValue(line);
    })
    .join('\n');
}

function highlightHtml(code: string): string {
  return highlightWithPattern(
    code,
    /(<!--[\s\S]*?-->|<\/?[A-Za-z][A-Za-z0-9:-]*|\/>|>|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\b[A-Za-z_:][A-Za-z0-9_.:-]*(?==))/g,
    (m) => {
      const t = m[0];
      if (t.startsWith('<!--')) return 'comment';
      if (t.startsWith('<') || t === '>' || t === '/>') return 'keyword';
      if (t.startsWith('"') || t.startsWith("'")) return 'string';
      return 'key';
    }
  );
}

function highlightCss(code: string): string {
  return highlightWithPattern(
    code,
    /(\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|@[a-z-]+|#[0-9a-fA-F]{3,8}\b|\b\d+(?:\.\d+)?(?:px|rem|em|%|vh|vw|s|ms)?\b|[a-z-]+(?=\s*:))/g,
    (m) => {
      const t = m[0];
      if (t.startsWith('/*')) return 'comment';
      if (t.startsWith('"') || t.startsWith("'")) return 'string';
      if (t.startsWith('@')) return 'keyword';
      if (t.startsWith('#') || /^\d/.test(t)) return 'number';
      return 'key';
    }
  );
}

const CODE_KEYWORDS: Partial<Record<SyntaxLanguage, Set<string>>> = {
  javascript: new Set([
    'async', 'await', 'break', 'case', 'catch', 'class', 'const', 'continue', 'default',
    'delete', 'do', 'else', 'export', 'extends', 'false', 'finally', 'for', 'from',
    'function', 'if', 'import', 'in', 'instanceof', 'interface', 'let', 'new', 'null',
    'of', 'return', 'static', 'switch', 'this', 'throw', 'true', 'try', 'type', 'typeof',
    'undefined', 'var', 'void', 'while',
  ]),
  rust: new Set([
    'as', 'async', 'await', 'break', 'const', 'continue', 'crate', 'dyn', 'else', 'enum',
    'extern', 'false', 'fn', 'for', 'if', 'impl', 'in', 'let', 'loop', 'match', 'mod',
    'move', 'mut', 'pub', 'ref', 'return', 'self', 'Self', 'static', 'struct', 'super',
    'trait', 'true', 'type', 'unsafe', 'use', 'where', 'while', 'Ok', 'Err', 'Some', 'None',
  ]),
  go: new Set([
    'break', 'case', 'chan', 'const', 'continue', 'default', 'defer', 'else', 'fallthrough',
    'false', 'for', 'func', 'go', 'goto', 'if', 'import', 'interface', 'map', 'nil',
    'package', 'range', 'return', 'select', 'struct', 'switch', 'true', 'type', 'var',
  ]),
  python: new Set([
    'and', 'as', 'assert', 'async', 'await', 'break', 'class', 'continue', 'def', 'del',
    'elif', 'else', 'except', 'False', 'finally', 'for', 'from', 'global', 'if', 'import',
    'in', 'is', 'lambda', 'None', 'not', 'or', 'pass', 'raise', 'return', 'True', 'try',
    'while', 'with', 'yield',
  ]),
  shell: new Set([
    'if', 'then', 'else', 'elif', 'fi', 'for', 'while', 'do', 'done', 'case', 'esac',
    'in', 'function', 'return', 'exit', 'export', 'local', 'readonly', 'true', 'false',
    'FROM', 'RUN', 'COPY', 'ADD', 'ENV', 'WORKDIR', 'EXPOSE', 'CMD', 'ENTRYPOINT', 'ARG',
  ]),
  sql: new Set([
    'SELECT', 'FROM', 'WHERE', 'INSERT', 'INTO', 'VALUES', 'UPDATE', 'SET', 'DELETE',
    'CREATE', 'TABLE', 'INDEX', 'ALTER', 'DROP', 'JOIN', 'LEFT', 'RIGHT', 'INNER', 'ON',
    'AND', 'OR', 'NOT', 'NULL', 'PRIMARY', 'KEY', 'FOREIGN', 'REFERENCES', 'ORDER', 'BY',
    'GROUP', 'LIMIT', 'OFFSET', 'ASC', 'DESC', 'AS', 'IF', 'EXISTS', 'UNIQUE', 'DEFAULT',
    'select', 'from', 'where', 'insert', 'into', 'values', 'update', 'set', 'delete',
    'create', 'table', 'index', 'alter', 'drop', 'join', 'left', 'right', 'inner', 'on',
    'and', 'or', 'not', 'null', 'primary', 'key', 'order', 'by', 'group', 'limit', 'as',
  ]),
  c: new Set([
    'auto', 'bool', 'break', 'case', 'char', 'class', 'const', 'continue', 'default', 'do',
    'double', 'else', 'enum', 'extends', 'false', 'final', 'float', 'for', 'if', 'implements',
    'import', 'include', 'int', 'interface', 'long', 'new', 'null', 'package', 'private',
    'protected', 'public', 'return', 'short', 'static', 'struct', 'switch', 'this', 'true',
    'typedef', 'unsigned', 'void', 'while',
  ]),
};

function highlightCodeLike(code: string, lang: SyntaxLanguage): string {
  const keywords = CODE_KEYWORDS[lang] || new Set<string>();
  const commentRe =
    lang === 'python' || lang === 'shell'
      ? '#.*$'
      : lang === 'sql'
      ? '--.*$|\\/\\*[\\s\\S]*?\\*\\/'
      : '\\/\\/.*$|\\/\\*[\\s\\S]*?\\*\\/';
  const pattern = new RegExp(
    `(${commentRe}|"(?:\\\\.|[^"\\\\])*"|'(?:\\\\.|[^'\\\\])*'|\`(?:\\\\.|[^\`\\\\])*\`|\\b\\d+(?:\\.\\d+)?\\b|\\b[A-Za-z_][A-Za-z0-9_]*\\b)`,
    'gm'
  );

  return highlightWithPattern(code, pattern, (m) => {
    const t = m[0];
    if (
      t.startsWith('//') ||
      t.startsWith('/*') ||
      (t.startsWith('#') && (lang === 'python' || lang === 'shell')) ||
      (t.startsWith('--') && lang === 'sql')
    ) {
      return 'comment';
    }
    if (t.startsWith('"') || t.startsWith("'") || t.startsWith('`')) return 'string';
    if (/^\d/.test(t)) return 'number';
    if (keywords.has(t)) return 'keyword';
    if (/^[A-Z][A-Za-z0-9_]+$/.test(t) && lang !== 'sql' && lang !== 'shell') return 'type';
    return null;
  });
}

export function highlightCode(code: string, lang: SyntaxLanguage): string {
  switch (lang) {
    case 'markdown':
      return highlightMarkdown(code);
    case 'json':
      return highlightJson(code);
    case 'yaml':
      return highlightYaml(code);
    case 'toml':
      return highlightToml(code);
    case 'html':
      return highlightHtml(code);
    case 'css':
      return highlightCss(code);
    case 'plain':
      return escapeHtml(code);
    default:
      return highlightCodeLike(code, lang);
  }
}
