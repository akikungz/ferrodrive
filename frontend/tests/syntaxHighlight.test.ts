import { describe, expect, it } from 'vitest';
import {
  detectLanguage,
  highlightCode,
  languageLabel,
} from '../src/utils/syntaxHighlight';

describe('syntaxHighlight', () => {
  it('detects languages from filename and extension', () => {
    expect(detectLanguage('docker-compose.yml', 'yml')).toBe('yaml');
    expect(detectLanguage('Dockerfile', '')).toBe('shell');
    expect(detectLanguage('.env.example', 'example')).toBe('toml');
    expect(detectLanguage('main.rs', 'rs')).toBe('rust');
    expect(detectLanguage('App.tsx', 'tsx')).toBe('javascript');
    expect(detectLanguage('notes.txt', 'txt')).toBe('plain');
    expect(languageLabel('markdown')).toBe('Markdown');
  });

  it('escapes HTML safely to prevent XSS', () => {
    const out = highlightCode('<script>alert("x")</script>', 'plain');
    expect(out).not.toContain('<script>');
    expect(out).toContain('&lt;script&gt;');

    const htmlOut = highlightCode('<img src=x onerror=alert(1)>', 'html');
    expect(htmlOut).not.toContain('<img');
    expect(htmlOut).toContain('&lt;img');
  });

  it('highlights YAML keys, comments, strings, booleans, and numbers', () => {
    const sample = '# comment\nport: 8080\nenabled: true\nname: "ferrodrive"';
    const out = highlightCode(sample, 'yaml');
    expect(out).toContain('tok-comment');
    expect(out).toContain('<span class="tok-key">port</span>');
    expect(out).toContain('<span class="tok-number">8080</span>');
    expect(out).toContain('<span class="tok-keyword">true</span>');
    expect(out).toContain('<span class="tok-string">&quot;ferrodrive&quot;</span>'.replace(/&quot;/g, '"'));
  });

  it('highlights JSON keys and values cleanly', () => {
    const sample = '{"name": "ferrodrive", "count": 42, "active": false}';
    const out = highlightCode(sample, 'json');
    expect(out).toContain('<span class="tok-key">"name"</span>');
    expect(out).toContain('<span class="tok-string">"ferrodrive"</span>');
    expect(out).toContain('<span class="tok-number">42</span>');
    expect(out).toContain('<span class="tok-keyword">false</span>');
  });

  it('highlights Markdown headings, inline code, and bold text', () => {
    const sample = '# Title\n\nUse **Rust** and `cargo test`.';
    const out = highlightCode(sample, 'markdown');
    expect(out).toContain('<span class="tok-heading"># Title</span>');
    expect(out).toContain('<span class="tok-keyword">**Rust**</span>');
    expect(out).toContain('<span class="tok-string">`cargo test`</span>');
  });

  it('highlights Rust keywords, types, comments, and strings', () => {
    const sample = '// hi\npub fn main() -> Result<(), Error> { let x = "ok"; }';
    const out = highlightCode(sample, 'rust');
    expect(out).toContain('tok-comment');
    expect(out).toContain('<span class="tok-keyword">pub</span>');
    expect(out).toContain('<span class="tok-keyword">fn</span>');
    expect(out).toContain('<span class="tok-type">Result</span>');
    expect(out).toContain('<span class="tok-string">"ok"</span>');
  });
});
