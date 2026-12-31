#!/usr/bin/env node
// Converts configs of hotkey-hub 3 (.jsonc) to Lua:
//   node scripts/jsonc-to-lua.js <config.jsonc | folder> <output folder> [--rename 'regex=replacement']...
//
// --rename changes names of variables that are not described in the config, e.g. 'wid(se|ol)=wids.$1'.
// Existing files are never overwritten. Whatever can't be translated becomes error("TODO ...") and is listed.
const fs = require('fs');
const path = require('path');
const acorn = require('acorn');
const {parse} = require('jsonc-parser');

const LUA_WORDS = new Set(('and break do else elseif end false for function goto if in local nil not or repeat return then ' +
  'true until while').split(' '));
const TYPES = fs.readFileSync(path.join(__dirname, '../types/hotkey-hub.d.lua'), 'utf8');
const API = new Set([...TYPES.matchAll(/^function (\w+)/gmu)].map(m => m[1]).concat('platform', 'print'));
const FALSY = new Set([undefined, null, false, 0, '']);
const isIdentifier = s => /^[A-Za-z_]\w*$/u.test(s) && !LUA_WORDS.has(s);
const indent = lines => lines.map(l => l && `  ${l}`);
const string = s => `"${s.replace(/\\/gu, '\\\\').replace(/"/gu, '\\"').replace(/\n/gu, '\\n').replace(/\r/gu, '\\r')}"`;
const isRef = v => v && typeof v === 'object' && !Array.isArray(v) && Object.keys(v).length === 1 && typeof v.$ref === 'string';

class Converter {
  constructor(config, renames, file) {
    // types are shared by all files of a folder
    this.typePrefix = file.replace(/(?:^|\W+)(\w)/gu, (_, letter) => letter.toUpperCase()).replace(/^(?=\d)/u, 'Config');
    this.config = config;
    this.renames = renames;
    this.problems = [];
    this.saved = new Set(); // variables that come from variables.json
    this.variables = config.variables ?? {};
    this.macros = config.macros ?? {};
    this.scope = new Set(); // arguments of the current macro
    this.functions = {};
    for (const name of Object.keys(this.macros)) {
      let lua = name;
      if (API.has(name)) {
        lua = name === 'keyPress' ? 'press' : `${name}AndWait`;
      }
      this.functions[name] = lua.replace(/\W/gu, '_');
    }
  }

  todo(text) {
    this.problems.push(text);
    return `error(${string(`TODO ${text}`)})`;
  }

  // --- values and names

  /** A delay with randomness is a table in the old config: it's split into a number and its options. */
  isDelayObject(name) {
    const value = this.variables[name];
    return value && typeof value === 'object' && typeof value.delay === 'number';
  }

  name(name) {
    if (this.scope.has(name)) {
      return this.local(name);
    }
    if (name in this.variables) {
      return this.local(name);
    }
    for (const [regex, replacement] of this.renames) {
      if (regex.test(name)) {
        const renamed = name.replace(regex, replacement);
        this.saved.add(renamed.split('.')[0]);
        return renamed;
      }
    }
    this.saved.add(name);
    return this.local(name);
  }

  local(name) {
    const clean = name.replace(/\W/gu, '_');
    return LUA_WORDS.has(clean) || API.has(clean) || Object.values(this.functions).includes(clean) ? `${clean}_` : clean;
  }

  value(v) {
    if (isRef(v)) {
      return this.expression(v.$ref);
    }
    if (Array.isArray(v)) {
      return `{${v.map(x => this.value(x)).join(', ')}}`;
    }
    if (v && typeof v === 'object') {
      const fields = Object.entries(v).map(([k, x]) => `${isIdentifier(k) ? k : `[${string(k)}]`} = ${this.value(x)}`);
      return `{${fields.join(', ')}}`;
    }
    return typeof v === 'string' ? string(v) : v === null || v === undefined ? 'nil' : String(v);
  }

  options(object) {
    const defined = Object.fromEntries(Object.entries(object).filter(([, v]) => v !== undefined));
    return Object.keys(defined).length > 0 ? `, ${this.value(defined)}` : '';
  }

  // --- JavaScript expressions

  expression(text) {
    try {
      return this.js(acorn.parseExpressionAt(text, 0, {ecmaVersion: 2022}));
    } catch (e) {
      return this.todo(`${e.message}: ${text}`);
    }
  }

  js(node) {
    const unsupported = () => {
      throw Error(`can't translate ${node.type}`);
    };
    const wrap = (inner) => /^(?:Binary|Logical|Conditional)/u.test(inner.type) ? `(${this.js(inner)})` : this.js(inner);
    const isText = (n) => n.type === 'TemplateLiteral' || n.type === 'Literal' && typeof n.value === 'string' ||
      n.type === 'BinaryExpression' && n.operator === '+' && (isText(n.left) || isText(n.right));
    switch (node.type) {
      case 'Literal':
        return node.regex ? unsupported() : this.value(node.value);
      case 'Identifier':
        return node.name === 'undefined' ? 'nil' : this.name(node.name);
      case 'ArrayExpression':
        return `{${node.elements.map(e => this.js(e)).join(', ')}}`;
      case 'TemplateLiteral': {
        const parts = node.quasis.flatMap((q, i) => [
          ...(q.value.cooked ? [string(q.value.cooked)] : []),
          ...(node.expressions[i] ? [`tostring(${this.js(node.expressions[i])})`] : []),
        ]);
        return parts.join(' .. ') || '""';
      }
      case 'UnaryExpression':
        if (node.operator === '!') {
          return `not ${this.condition(node.argument, true)}`;
        }
        return node.operator === '-' ? `-${wrap(node.argument)}` : unsupported();
      case 'LogicalExpression':
        return node.operator === '??' ? unsupported() : `${wrap(node.left)} ${node.operator === '&&' ? 'and' : 'or'} ${wrap(node.right)}`;
      case 'BinaryExpression': {
        if (node.left.type === 'UnaryExpression' && node.left.operator === 'typeof' && node.right.value === 'undefined') {
          return `${this.js(node.left.argument)} ${/^!/u.test(node.operator) ? '~=' : '=='} nil`;
        }
        const operators = {'===': '==', '==': '==', '!==': '~=', '!=': '~=', '<': '<', '>': '>', '<=': '<=', '>=': '>=',
          '+': isText(node) ? '..' : '+', '-': '-', '*': '*', '/': '/', '%': '%'};
        const operator = operators[node.operator] ?? unsupported();
        return `${wrap(node.left)} ${operator} ${wrap(node.right)}`;
      }
      case 'ConditionalExpression':
        // `a and b or c` gives c when b is nil or false
        if (node.consequent.type !== 'Literal' || FALSY.has(node.consequent.value) && node.consequent.value !== 0 && node.consequent.value !== '') {
          return unsupported();
        }
        return `${this.condition(node.test)} and ${wrap(node.consequent)} or ${wrap(node.alternate)}`;
      case 'MemberExpression':
        return this.member(node);
      case 'CallExpression':
        return this.call(node, unsupported);
      default:
        return unsupported();
    }
  }

  member(node) {
    const full = !node.computed && node.object.type === 'Identifier' ? `${node.object.name}.${node.property.name}` : '';
    if (full === 'process.platform') {
      return 'platform';
    }
    if (full && node.property.name === 'delay' && !this.scope.has(node.object.name) && this.isDelayObject(node.object.name)) {
      return this.name(node.object.name);
    }
    let object = this.js(node.object);
    if (!/^[\w.[\]"]+$/u.test(object)) {
      object = `(${object})`;
    }
    if (!node.computed) {
      return node.property.name === 'length' ? `#${object}` : isIdentifier(node.property.name) ? `${object}.${node.property.name}` : `${object}[${string(node.property.name)}]`;
    }
    if (node.property.type === 'Literal') {
      return typeof node.property.value === 'number' ? `${object}[${node.property.value + 1}]` : `${object}[${string(node.property.value)}]`;
    }
    const {property} = node;
    if (property.type === 'BinaryExpression' && property.operator === '-' && property.right.value === 1) {
      return `${object}[${this.js(property.left)}]`;
    }
    return `${object}[${this.js(property)} + 1]`; // Lua counts from 1
  }

  call(node, unsupported) {
    const callee = node.callee.type === 'MemberExpression' && !node.callee.computed && node.callee.object.type === 'Identifier'
      ? `${node.callee.object.name}.${node.callee.property.name}` : '';
    const args = () => node.arguments.map(a => this.js(a)).join(', ');
    switch (callee) {
      case 'Date.now': return 'now()';
      case 'Math.round': return `math.floor(${args()} + 0.5)`;
      case 'Math.random': return 'math.random()';
      case 'Math.floor': case 'Math.ceil': case 'Math.abs': case 'Math.min': case 'Math.max':
        return `${callee.replace('Math', 'math')}(${args()})`;
      default: return unsupported();
    }
  }

  /** In Lua 0 and "" are true. Comparisons don't care, plain variables do. */
  condition(node, group = false) {
    const code = this.js(node);
    if (/^(?:Identifier|MemberExpression)$/u.test(node.type)) {
      const type = this.scope.has(node.name) ? this.types[node.name] : undefined;
      const checks = [
        code,
        ...(type === 'string' || type === 'object' || type === 'boolean' ? [] : [`${code} ~= 0`]),
        ...(type === 'number' || type === 'integer' || type === 'object' || type === 'boolean' ? [] : [`${code} ~= ""`]),
      ].join(' and ');
      return group && checks !== code ? `(${checks})` : checks;
    }
    return group && /^(?:Binary|Logical|Conditional)/u.test(node.type) ? `(${code})` : code;
  }

  conditionText(text) {
    if (typeof text !== 'string') {
      return isRef(text) ? this.conditionText(text.$ref) : String(Boolean(text));
    }
    try {
      return this.condition(acorn.parseExpressionAt(text, 0, {ecmaVersion: 2022}));
    } catch (e) {
      return this.todo(`${e.message}: ${text}`);
    }
  }

  // --- commands

  assign(target, code) {
    if (typeof target !== 'string') {
      return [this.todo(`the name of the variable comes from ${JSON.stringify(target)}`)];
    }
    const [root] = target.split(/[.[]/u);
    if (!this.scope.has(root) && target.includes('.') && this.isDelayObject(root) && target !== `${root}.delay`) {
      return [`${this.name(root)}Opts${target.slice(root.length)} = ${code}`];
    }
    const lua = this.expression(target);
    const lines = [`${lua} = ${code}`];
    if (!this.scope.has(root) && !(root in this.variables)) {
      const table = lua.split('.')[0];
      lines.push(`persistVariable(${string(table)}, ${table})`);
    }
    return lines;
  }

  commands(list) {
    return (list ?? []).flatMap(c => this.command(c));
  }

  /** `function() ... end`, on one line if it's short. */
  func(lines, tail = '', comment = '') {
    if (lines.length === 1 && !comment && !lines[0].includes('--')) {
      return [`function() ${lines[0]} end${tail}`];
    }
    return [`function()${comment ? ` -- ${comment}` : ''}`, ...indent(lines), `end${tail}`];
  }

  /** `name(first, function() ... end, last)` */
  block(head, lines, last = '') {
    const [first, ...rest] = this.func(lines, `${last})`);
    return [`${head}${first}`, ...rest];
  }

  parallel(head, functions) {
    return [head, ...indent(functions.flatMap(({lines, name}, i) =>
      this.func(lines, i < functions.length - 1 ? ',' : '', lines.length > 1 ? name : ''))), ')'];
  }

  command(c) {
    const known = ['macro', 'performOnRemote', 'get', 'transaction', 'threads', 'shuffle', 'if', 'loop', 'try', 'expression',
      'delay', 'prompt', 'promptConfig', 'reloadConfig', 'reloadVariables', 'print'];
    const kind = known.find(k => k in c);
    return kind ? this[kind === 'expression' ? 'assignExpression' : kind](c) : [this.todo(`unknown command ${JSON.stringify(c)}`)];
  }

  macro({macro, variables = {}}) {
    const definition = this.macros[macro];
    if (!definition) {
      return [this.todo(`macro ${macro} doesn't exist`)];
    }
    const required = definition.requiredVariables ?? [];
    const rest = {...variables};
    const args = required.map(name => {
      delete rest[name];
      return this.value(variables[name]);
    });
    const options = this.options(rest);
    return [`${this.functions[macro]}(${args.join(', ')}${args.length > 0 ? options : options.slice(2)})`];
  }

  performOnRemote({performOnRemote, destination, variables = {}, assignVariable}) {
    const required = {keyPress: ['key'], typeText: ['text'], setKeyboardLayout: ['layout'], mouseClick: [], mouseMove: ['x', 'y'],
      mouseMoveLeftClick: ['x', 'y'], focusWindow: ['wid'], focusProcessWindow: ['pid'], setWindowBounds: ['wid', 'bounds'],
      launchExe: ['path'], killExeByName: ['name'], killExeByPid: ['pid']}[performOnRemote];
    const code = this.remoteCall(performOnRemote, destination, variables, required);
    return assignVariable ? this.assign(assignVariable, code) : [code];
  }

  remoteCall(name, destination, variables, required) {
    const rest = {...variables};
    required.forEach(r => delete rest[r]);
    return `${name}(${[destination, ...required.map(r => variables[r])].map(v => this.value(v)).join(', ')}${this.options(rest)})`;
  }

  get({get, destination, variables = {}, assignVariable}) {
    const required = {getWindow: ['wid'], getPidsByName: ['name'], getWindowsIdByPid: ['pid'],
      getWindowsIdByMultiplePids: ['pids'], getProcessInfo: ['pid'], getMonitorInfo: ['mid']}[get] ?? [];
    const code = this.remoteCall(get, destination, variables, required);
    if (!Array.isArray(assignVariable)) {
      return assignVariable ? this.assign(assignVariable, code) : [code];
    }
    return ['do', ...indent([
      `local values = ${code}`,
      `if #values ~= ${assignVariable.length} then error("Expected ${assignVariable.length} values, got " .. #values) end`,
      ...assignVariable.flatMap((name, i) => this.assign(name, `values[${i + 1}]`)),
    ]), 'end'];
  }

  transaction({transaction, commands, priority}) {
    return this.block(`transaction(${this.value(transaction)}, `, this.commands(commands), this.options({priority}));
  }

  threads({threads}) {
    return this.parallel('threads(', threads.map(t => ({lines: this.commands(t.commands), name: t.name})));
  }

  shuffle({shuffle, commands}) {
    return this.parallel(`shuffle(${string(shuffle)},`, commands.map(c => ({lines: this.command(c)})));
  }

  if(c) {
    const otherwise = c.else ? ['else', ...indent(this.commands(c.else))] : [];
    const then = this.commands(c.then);
    if (then.length === 1 && otherwise.length <= 2) {
      const code = [`if ${this.conditionText(c.if)} then ${then[0]}`, ...otherwise.map(l => l.trim()), 'end'].join(' ');
      if (code.length <= 110) {
        return [code];
      }
    }
    return [`if ${this.conditionText(c.if)} then`, ...indent(then), ...otherwise, 'end'];
  }

  loop({loop, commands}) {
    const lines = this.commands(commands);
    if (lines.length === 0) {
      return []; // the old app left such a loop right away
    }
    let head = `while ${this.conditionText(loop)} do`;
    if (typeof loop === 'number') {
      head = loop < 0 ? 'while true do' : `for _ = 1, ${loop} do`;
    }
    return [head, ...indent(lines), 'end'];
  }

  try(c) {
    if (c.finally) {
      return [this.todo('finally')];
    }
    const lines = this.commands(c.try);
    const caught = this.commands(c.catch);
    if (caught.length === 0) {
      return this.block('try(', lines);
    }
    const first = this.func(lines, ',');
    const second = this.func(caught, ')');
    return [`try(${first[0]}`, ...first.slice(1, -1), ...(first.length > 1 ? [`${first.at(-1)} ${second[0]}`] : second.slice(0, 1)), ...second.slice(1)];
  }

  assignExpression({expression, assignVariable, assignLocalVariable}) {
    const target = assignVariable ?? assignLocalVariable;
    const node = acorn.parseExpressionAt(expression, 0, {ecmaVersion: 2022});
    if (node.type === 'ConditionalExpression' && node.consequent.type !== 'Literal') {
      const branch = part => indent(this.assign(target, this.expression(expression.slice(part.start, part.end))));
      return [`if ${this.condition(node.test)} then`, ...branch(node.consequent), 'else', ...branch(node.alternate), 'end'];
    }
    return this.assign(target, this.expression(expression));
  }

  delay({delay, ...options}) {
    if (isRef(delay) && !this.scope.has(delay.$ref) && this.isDelayObject(delay.$ref)) {
      const name = this.name(delay.$ref);
      return Object.keys(options).length > 0
        ? [this.todo(`delay ${delay.$ref} with other options next to it`)]
        : [`delay(${name}, ${name}Opts)`];
    }
    return [`delay(${this.value(delay)}${this.options(options)})`];
  }

  prompt({prompt}) {
    const {type, name, message, choices, initial} = prompt;
    const text = this.value(message);
    const functions = {text: 'promptText', password: 'promptPassword', invisible: 'promptPassword', number: 'promptNumber',
      confirm: 'promptConfirm', toggle: 'promptConfirm', select: 'promptSelect', multiselect: 'promptMultiselect'};
    if (!functions[type] || choices && choices.some(c => typeof c.value !== 'string' && c.value !== undefined)) {
      return [this.todo(`prompt ${JSON.stringify(prompt)}`)];
    }
    if (!choices) {
      return this.assign(name, `${functions[type]}(${text}${initial === undefined ? '' : `, ${this.value(initial)}`})`);
    }
    const same = choices.every(c => (c.value ?? c.title) === c.title);
    if (!same && type === 'multiselect') {
      return [this.todo(`prompt ${JSON.stringify(prompt)}`)];
    }
    const code = `${functions[type]}(${text}, ${this.value(choices.map(c => c.title))})`;
    const values = Object.fromEntries(choices.map(c => [c.title, c.value ?? c.title]));
    return this.assign(name, same ? code : `(${this.value(values)})[${code}]`);
  }

  promptConfig({promptConfig}) {
    return [`promptConfig(${promptConfig ? this.value(promptConfig) : ''})`];
  }

  reloadConfig({reloadConfig}) {
    const file = typeof reloadConfig === 'string' ? path.win32.basename(reloadConfig).replace(/\.jsonc?$/u, '.lua') : reloadConfig;
    return [`reloadConfig(${file ? this.value(file) : ''})`];
  }

  reloadVariables({reloadVariables}) {
    const file = typeof reloadVariables === 'string' ? reloadVariables.replace(/\.jsonc$/u, '.json') : reloadVariables;
    return [`reloadVariables(${file ? this.value(file) : ''})`];
  }

  print({print}) {
    return [`print(${this.expression(print)})`];
  }

  // --- whole config

  settings() {
    const {name, ips, clientPort, rgb} = this.config;
    const {keyMapFn, ...lights} = rgb ?? {};
    const lines = [
      ...(name ? [`name = ${string(name)},`] : []),
      ...(clientPort ? [`clientPort = ${clientPort},`] : []),
      ...(this.variables.delays?.httpRequest ? [`httpRequest = ${this.variables.delays.httpRequest},`] : []),
      ...(this.variables.delays?.httpRequestInit ? [`httpRequestInit = ${this.variables.delays.httpRequestInit},`] : []),
      'ips = {', ...indent(Object.entries(ips).map(([k, v]) => `${isIdentifier(k) ? k : `[${string(k)}]`} = ${string(v)},`)), '},',
      ...(rgb ? [`rgb = ${this.value(lights)},${keyMapFn ? ` -- ${this.todo(`keyMapFn ${keyMapFn}`)}` : ''}`] : []),
    ];
    return ['config{', ...indent(lines), '}'].join('\n');
  }

  configVariables() {
    return Object.entries(this.variables).filter(([k]) => k !== 'delays').flatMap(([name, value]) => {
      if (this.isDelayObject(name)) {
        const {delay, ...options} = value;
        return [`local ${this.name(name)} = ${delay}`, `local ${this.name(name)}Opts = ${this.value(options)}`];
      }
      return [`local ${this.name(name)} = ${this.value(value)}`];
    }).join('\n');
  }

  luaType(name, schema = {}) {
    const type = {integer: 'integer', number: 'number', boolean: 'boolean', array: 'any[]', object: 'table'}[schema.type];
    if (type || schema.type !== 'string') {
      return type ?? 'any';
    }
    if (/^destination$/iu.test(name)) {
      return 'Pc';
    }
    return /^(?:key|keyPress)\d*$/u.test(name) ? 'Key' : 'string';
  }

  macroFunction([name, definition]) {
    const variables = definition.variables ?? {};
    const required = definition.requiredVariables ?? [];
    const optional = Object.keys(variables).filter(v => !required.includes(v));
    this.scope = new Set([...Object.keys(variables), ...required]);
    this.types = Object.fromEntries(Object.entries(variables).map(([k, v]) => [k, v.type]));
    const func = this.functions[name];
    const annotations = [];
    if (definition.description) {
      annotations.push(`---${definition.description.replace(/\s+/gu, ' ')}`);
    }
    const describe = v => variables[v]?.description ? ` ${variables[v].description.replace(/\s+/gu, ' ')}` : '';
    const options = `${this.typePrefix}${func[0].toUpperCase()}${func.slice(1)}Opts`;
    if (optional.length > 0) {
      annotations.unshift(`---@class ${options}`, ...optional.map(v => {
        const byDefault = variables[v].default === undefined ? '' : `${describe(v) ? '.' : ''} Default ${this.value(variables[v].default)}`;
        return `---@field ${v}? ${this.luaType(v, variables[v])}${describe(v)}${byDefault}`;
      }), '');
    }
    annotations.push(...required.map(v => `---@param ${this.local(v)} ${this.luaType(v, variables[v])}${describe(v)}`));
    if (optional.length > 0) {
      annotations.push(`---@param opts? ${options}`);
    }
    const defaults = optional.map(v => {
      const read = isIdentifier(v) ? `opts.${v}` : `opts[${string(v)}]`;
      const value = variables[v].default;
      if (value === undefined) {
        return `local ${this.local(v)} = ${read}`;
      }
      return value === true ? `local ${this.local(v)} = ${read} ~= false` : `local ${this.local(v)} = ${read} or ${this.value(value)}`;
    });
    const args = [...required.map(v => this.local(v)), ...(optional.length > 0 ? ['opts'] : [])];
    const body = [...(optional.length > 0 ? ['opts = opts or {}', ...defaults] : []), ...this.commands(definition.commands)];
    this.scope = new Set();
    this.types = {};
    return [...annotations, `function ${func}(${args.join(', ')})`, ...indent(body), 'end'].join('\n');
  }

  shortcutCall({shortCut, name, commands, behaviour}) {
    const options = typeof behaviour === 'object' ? {behaviour: behaviour.type, groupWith: behaviour.groupWith} : {behaviour};
    if (options.behaviour === 'stacking') {
      delete options.behaviour;
      delete options.groupWith;
    }
    return this.block(`shortcut(${string(shortCut)}, ${string(name)}, `, this.commands(commands), this.options(options)).join('\n');
  }

  convert() {
    this.types = {};
    const macros = Object.entries(this.macros).map(m => this.macroFunction(m));
    const shortcuts = this.config.combinations.map(c => this.shortcutCall(c));
    // macros can call each other in any order, so their names are declared first
    const names = Object.values(this.functions);
    const functions = names.length === 1 ? macros.map(m => m.replace(/^function /mu, 'local function ')) : [`local ${names.join(', ')}`, ...macros];
    return `${[this.settings(), this.configVariables(), ...functions, ...shortcuts].filter(Boolean).join('\n\n')}\n`;
  }
}

function main() {
  const renames = [];
  const files = [];
  const args = process.argv.slice(2);
  while (args.length > 0) {
    const arg = args.shift();
    if (arg === '--rename') {
      const [from, to] = args.shift().split('=');
      renames.push([new RegExp(`^${from}$`, 'u'), to]);
    } else {
      files.push(arg);
    }
  }
  const [input, output] = files;
  if (!output) {
    throw Error('Usage: jsonc-to-lua.js <config.jsonc | folder> <output folder> [--rename regex=replacement]');
  }
  const inputs = fs.statSync(input).isDirectory()
    ? fs.readdirSync(input).filter(f => f.endsWith('.jsonc')).map(f => path.join(input, f)) : [input];
  fs.mkdirSync(output, {recursive: true});
  for (const file of inputs) {
    const target = path.join(output, path.basename(file).replace(/\.jsonc$/u, '.lua'));
    if (fs.existsSync(target)) {
      console.log(`${path.basename(target)}: already exists, skipped`);
      continue;
    }
    const errors = [];
    const config = parse(fs.readFileSync(file, 'utf8'), errors, {allowTrailingComma: true});
    if (errors.length > 0 || !config?.combinations || !config.ips) {
      console.log(`${path.basename(file)}: not a valid config, skipped`);
      continue;
    }
    const converter = new Converter(config, renames, path.basename(file, '.jsonc'));
    fs.writeFileSync(target, converter.convert());
    console.log(`${path.basename(target)}: ${config.combinations.length} shortcuts. Needs saved variables: ${[...converter.saved].join(', ') || 'none'}`);
    converter.problems.forEach(p => console.log(`  TODO ${p}`));
  }
}

main();
