#!/usr/bin/env node
// Writes CONFIG.md from types/hotkey-hub.d.lua: node scripts/config-doc.js
const fs = require('fs');
const path = require('path');

const root = path.join(__dirname, '..');
const [head, ...rest] = fs.readFileSync(path.join(root, 'types/hotkey-hub.d.lua'), 'utf8').split(/^-{70,}\n-- (?=.+\n(?:-- .+\n)*-{70,}$)/mu);
const code = text => `\`${text.trim().replace(/\|/gu, '\\|')}\``;

/** "ms number Some text" -> the type can contain spaces around | and inside fun(...) and "..." */
function splitType(text) {
  const [type] = /^(?:fun\([^)]*\)(?::\s*\w+)?|"[^"]*"|[\w<>[\], ]*?[\w>\]])(?:\s*\|\s*(?:"[^"]*"|[\w[\]]+))*(?=\s|$)/u.exec(text) ?? [text];
  return [type, text.slice(type.length).trim()];
}

function item(lines) {
  const text = [];
  const rows = [];
  let title = '';
  let returns = '';
  const values = [];
  for (const line of lines) {
    let m;
    if ((m = /^---@(?:param|field) (\S+) (.*)/u.exec(line))) {
      const [type, about] = splitType(m[2]);
      rows.push(`| ${code(m[1])} | ${code(type)} | ${about} |`);
    } else if ((m = /^---@class (\w+)\s*(.*)/u.exec(line)) || (m = /^---@alias (\w+)\s*(.*)/u.exec(line))) {
      title = m[1];
      const isAlias = line.startsWith('---@alias');
      text.push(...(m[2] ? [isAlias ? `Same as ${code(m[2])}` : m[2]] : []));
    } else if ((m = /^---\| (.*)/u.exec(line))) {
      values.push(m[1].startsWith('"') ? `\`${m[1].slice(1, -1).replace('\\\\', '\\')}\``.replace('```', '`` ` ``') : m[1]);
    } else if ((m = /^---@(?:return|type) (.*)/u.exec(line))) {
      returns = `${line.startsWith('---@type') ? 'Value' : 'Returns'}: ${code(m[1])}`;
    } else if ((m = /^function (\w+)\((.*)\) end/u.exec(line))) {
      title = `${m[1]}(${m[2]})`;
    } else if ((m = /^(\w+) = nil/u.exec(line))) {
      title = m[1];
    } else if (line.startsWith('---')) {
      text.push(line.slice(3));
    }
  }
  if (!title) {
    return '';
  }
  return [`### ${title}`, text.join('  \n'), values.join(', '),
    rows.length > 0 ? ['| Name | Type | Description |', '|---|---|---|', ...rows].join('\n') : '', returns].filter(Boolean).join('\n\n');
}

const intro = head.split('\n').slice(2).map(l => l.replace(/^-- ?/u, '').replace(/^ {2}(?=\*)/u, '')).join('\n').trim();
const sections = rest.map((section) => {
  const [title, ...lines] = section.split('\n');
  const body = lines.slice(lines.findIndex(l => /^-{70,}$/u.test(l)) + 1).join('\n');
  return [`## ${title}`, ...body.split(/\n\s*\n/u).map(b => item(b.split('\n')))].filter(Boolean).join('\n\n');
});
fs.writeFileSync(path.join(root, 'CONFIG.md'), `# Hotkey Hub config\n\n${intro}\n\n${sections.join('\n\n')}\n`);
