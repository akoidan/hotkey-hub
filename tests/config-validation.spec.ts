// What a config file accepts and rejects, and what parsing it does to variables.
// Configs are given inline as strings, so every case shows the exact input.
import {Test} from '@nestjs/testing';
import {Logger} from '@nestjs/common';
import {AsyncLocalStorage} from 'async_hooks';
import {ConfigService} from '@/config/config-service';
import {ConfigReaderService} from '@/config/config-reader-service';
import {ENV} from '@/config/types/config-path';
import {SAVE_TIMEOUT} from '@/config/config-model';
import {ASYNC_PROVIDER} from '@/asyncstore/async-storage-const';
import {ConfigsPathService} from '@/config/configs-path.service';

const CONFIG_PATH = 'C:/configs/test.jsonc';

interface Reader {
  config: string;
  variables: string | null;
}

async function load(
  config: object | string,
  variables: object | string | null = null,
  saveTimeout: number = -1,
): Promise<{service: ConfigService, reader: Reader, save: jest.Mock}> {
  const save = jest.fn().mockResolvedValue(undefined);
  const reader: Reader = {
    config: typeof config === 'string' ? config : JSON.stringify(config),
    variables: typeof variables === 'string' ? variables : variables ? JSON.stringify(variables) : null,
  };
  const module = await Test.createTestingModule({
    providers: [
      ConfigService,
      Logger,
      {provide: ASYNC_PROVIDER, useValue: new AsyncLocalStorage<Map<string, any>>()},
      {provide: SAVE_TIMEOUT, useValue: saveTimeout},
      {provide: ENV, useValue: {}},
      {
        provide: ConfigReaderService,
        useValue: {
          getConfigPath: (): string => CONFIG_PATH,
          loadConfigString: async(): Promise<string> => reader.config,
          loadVariablesConfigString: async(): Promise<string | null> => reader.variables,
          saveVariablesConfigString: save,
        },
      },
    ],
  }).compile();
  const service = module.get(ConfigService);
  await service.parseConfig();
  return {service, reader, save};
}

const press = (destination: any = 'pc1'): object => ({destination, performOnRemote: 'keyPress', variables: {key: 'a'}});

function withCommands(commands: any[], extra: object = {}): object {
  return {
    ips: {pc1: '127.0.0.1'},
    combinations: [{name: 'test', shortCut: 'Alt+1', commands}],
    ...extra,
  };
}

function withShortcuts(...shortCuts: string[]): object {
  return {
    ips: {pc1: '127.0.0.1'},
    combinations: shortCuts.map((shortCut, i) => ({name: `c${i}`, shortCut, commands: [press()]})),
  };
}

describe('Config validation', () => {
  describe('root', () => {
    it('accepts a minimal config and fills in defaults', async() => {
      const {service} = await load(withCommands([press()]));
      expect(service.getClientPort()).toBe(5000);
      expect(service.getCombinations()[0].behaviour).toBe('stacking');
      expect(service.getMacros()).toEqual({});
    });

    it('accepts comments and trailing commas (jsonc)', async() => {
      const {service} = await load(`{
        // remote pcs
        "ips": {"pc1": "127.0.0.1",},
        "combinations": [],
      }`);
      expect(service.getIps()).toEqual({pc1: '127.0.0.1'});
    });

    it('rejects unknown keys at the root and in a combination', async() => {
      await expect(load({...withCommands([press()]), unknownRootKey: 1})).rejects.toThrow(/unknownRootKey/u);
      await expect(load({
        ips: {pc1: '127.0.0.1'},
        combinations: [{name: 'x', shortCut: 'Alt+1', commands: [], unknownCombKey: 1}],
      })).rejects.toThrow(/unknownCombKey/u);
    });

    it('rejects a destination that is not in ips, accepts a $ref destination', async() => {
      await expect(load(withCommands([press('nowhere')]))).rejects.toThrow(/nowhere/u);
      await expect(load(withCommands([press({$ref: 'target'})]))).resolves.toBeDefined();
    });

    it('rejects an unknown remote command', async() => {
      await expect(load(withCommands([{destination: 'pc1', performOnRemote: 'explode', variables: {}}]))).rejects.toThrow();
    });
  });

  describe('shortcuts', () => {
    it.each([
      'Alt+1',
      'alt+1', // case insensitive
      'Control+Shift+a',
      'Control+Alt+Shift+s', // 3 modifiers
      'Alt+-',
      'Alt+end',
      'Right_alt+f12',
    ])('accepts %s', async(shortCut) => {
      await expect(load(withShortcuts(shortCut))).resolves.toBeDefined();
    });

    it.each([
      ['a', 'no modifier'],
      ['Alt', 'no key'],
      ['Alt+Alt+1', 'same modifier twice'],
      ['Ctrl+1', 'ctrl is not a modifier name, control is'],
      ['Alt+notakey', 'unknown key'],
      ['Control+Alt+Shift+Meta+1', 'more than 3 modifiers'],
      ['1+Alt', 'key before modifier'],
    ])('rejects %s (%s)', async(shortCut) => {
      await expect(load(withShortcuts(shortCut))).rejects.toThrow(/Shortcut requires format Modifier\+Key/u);
    });

    it('rejects the same shortcut twice, case insensitive', async() => {
      await expect(load(withShortcuts('Alt+1', 'alt+1'))).rejects.toThrow(/Shortcut alt\+1 already exists/u);
      await expect(load(withShortcuts('alt+1', 'Alt+1'))).rejects.toThrow(/Shortcut Alt\+1 already exists/u);
    });

    // KeybindingService sorts modifiers, so these are the same OS hotkey
    it('rejects the same shortcut with the modifiers in another order', async() => {
      await expect(load(withShortcuts('Alt+Shift+1', 'Shift+Alt+1'))).rejects.toThrow(/Shortcut Shift\+Alt\+1 already exists at index 0/u);
    });

    it('accepts behaviour as a name or as an object with groupWith, rejects unknown behaviour', async() => {
      const config = (behaviour: unknown): object => ({
        ips: {pc1: '127.0.0.1'},
        combinations: [{name: 'x', shortCut: 'Alt+1', commands: [], behaviour}],
      });
      await expect(load(config('pausable'))).resolves.toBeDefined();
      await expect(load(config({type: 'restart', groupWith: 'attack'}))).resolves.toBeDefined();
      await expect(load(config('toggle'))).rejects.toThrow();
      await expect(load(config({type: 'restart', unknown: 1}))).rejects.toThrow();
    });
  });

  describe('local commands', () => {
    it('rejects an expression that is not valid JS', async() => {
      await expect(load(withCommands([{assignVariable: 'x', expression: '1 +* 2'}]))).rejects.toThrow(/is not a valid expression/u);
    });

    it('expression needs exactly one of assignVariable / assignLocalVariable', async() => {
      await expect(load(withCommands([{assignVariable: 'x', expression: '1'}]))).resolves.toBeDefined();
      await expect(load(withCommands([{assignLocalVariable: 'x', expression: '1'}]))).resolves.toBeDefined();
      await expect(load(withCommands([{assignVariable: {$ref: 'name'}, expression: '1'}]))).resolves.toBeDefined();
      await expect(load(withCommands([{assignVariable: 'x', assignLocalVariable: 'y', expression: '1'}]))).rejects.toThrow();
      await expect(load(withCommands([{expression: '1'}]))).rejects.toThrow();
    });

    it('reloadConfig and reloadVariables are separate commands', async() => {
      await expect(load(withCommands([{reloadConfig: ''}]))).resolves.toBeDefined();
      await expect(load(withCommands([{reloadVariables: {$ref: 'v'}}]))).resolves.toBeDefined();
      await expect(load(withCommands([{reloadConfig: 'a.jsonc', reloadVariables: 'b.jsonc'}]))).rejects.toThrow();
    });

    it('rejects a loop without commands', async() => {
      await expect(load(withCommands([{loop: -1, commands: [press()]}]))).resolves.toBeDefined();
      await expect(load(withCommands([{loop: -1, commands: []}]))).rejects.toThrow();
    });

    it('thread name must be 1 to 10 characters', async() => {
      const threads = (name: string): object => withCommands([{threads: [{name, commands: [press()]}]}]);
      await expect(load(threads('tenletters'))).resolves.toBeDefined();
      await expect(load(threads('elevenchars'))).rejects.toThrow(/threads\.0\.name/u);
      await expect(load(threads(''))).rejects.toThrow(/threads\.0\.name/u);
    });

    it('keyPress durationDeviation is a fraction between 0 and 1', async() => {
      const key = (durationDeviation: number): object => withCommands([{...press(), variables: {key: 'a', duration: 100, durationDeviation}}]);
      await expect(load(key(0.3))).resolves.toBeDefined();
      await expect(load(key(1.5))).rejects.toThrow(/durationDeviation/u);
    });

    it('accepts a loop count, a loop condition and an if with optional else', async() => {
      await expect(load(withCommands([
        {loop: 3, commands: [press()]},
        {loop: 'i < 3', commands: [press()]},
        {if: 'x > 1', then: [press()]},
        {if: 'x > 1', then: [press()], else: [press()]},
      ]))).resolves.toBeDefined();
    });

    it('accepts try with only catch, only finally, or neither', async() => {
      await expect(load(withCommands([
        {try: [press()]},
        {try: [press()], catch: [press()]},
        {try: [press()], finally: [press()]},
      ]))).resolves.toBeDefined();
      await expect(load(withCommands([{try: [press()], else: [press()]}]))).rejects.toThrow();
    });

    it('transaction name can be a string or a $ref, null is not allowed anymore', async() => {
      await expect(load(withCommands([
        {transaction: 'pc1', commands: [press()]},
        {transaction: {$ref: 'destination'}, commands: [press()]},
      ]))).resolves.toBeDefined();
      await expect(load(withCommands([{transaction: null, commands: [press()]}]))).rejects.toThrow();
    });

    it('rejects a call to an unknown macro', async() => {
      await expect(load(withCommands([{macro: 'missing'}]))).rejects.toThrow(/Macro ""missing"" doesn't exist/u);
    });
  });

  describe('delays', () => {
    it('delay command: ms or $ref, deviations are fractions between 0 and 1', async() => {
      const delay = (d: object): object => withCommands([{delay: 100, ...d}]);
      await expect(load(delay({}))).resolves.toBeDefined();
      await expect(load(delay({delay: 0}))).resolves.toBeDefined();
      await expect(load(delay({delay: {$ref: 'wait'}, deviation: {$ref: 'dev'}, hugeDelay: {$ref: 'huge'}}))).resolves.toBeDefined();
      await expect(load(delay({deviation: 1, hugeDelay: 500, hugeDelayChance: 0.5, hugeDelayDeviation: 0}))).resolves.toBeDefined();
      await expect(load(delay({delay: -1}))).rejects.toThrow();
      await expect(load(delay({deviation: 1.5}))).rejects.toThrow();
      await expect(load(delay({hugeDelayChance: -0.1}))).rejects.toThrow();
      await expect(load(delay({unknown: 1}))).rejects.toThrow();
    });

    it('delayBefore/delayAfter are rejected on commands, macro calls and combinations', async() => {
      await expect(load(withCommands([{...press(), delayAfter: 10}]))).rejects.toThrow();
      await expect(load(withCommands([{macro: 'm', delayBefore: 10}], {macros: {m: {commands: [press()]}}}))).rejects.toThrow();
      const config = withCommands([press()]) as any;
      config.combinations[0].delayAfter = 10;
      await expect(load(config)).rejects.toThrow();
    });

    it('global delays are gone, only request timeouts are left', async() => {
      await expect(load(withCommands([press()], {variables: {delays: {afterCommand: 460}}}))).rejects.toThrow();
      await expect(load(withCommands([press()], {variables: {delays: {httpRequest: 100}}}))).resolves.toBeDefined();
    });

    it('config timeouts win over the variables file, the file ones are ignored', async() => {
      const {service} = await load(withCommands([press()], {variables: {delays: {httpRequest: 10}}}), {delays: {httpRequest: 25}});
      expect(service.getDelays().httpRequest).toBe(10);
      const {service: noTimeouts} = await load(withCommands([press()]), {delays: {httpRequest: 25}});
      expect(noTimeouts.getDelays().httpRequest).toBe(6000);
    });
  });

  describe('variables', () => {
    it('config variables override the same variables from the variables file, others are kept', async() => {
      const {service} = await load(
        withCommands([press()], {variables: {shared: 'from config', onlyConfig: 1}}),
        {shared: 'from file', onlyFile: 2},
      );
      expect(service.getVariables()).toMatchObject({shared: 'from config', onlyConfig: 1, onlyFile: 2});
    });

    it('remembers the loaded config path in configPath once', async() => {
      const {service} = await load(withCommands([press()]), {configPath: ['C:/configs/other.jsonc', CONFIG_PATH]});
      expect(service.getVariables().configPath).toEqual(['C:/configs/other.jsonc', CONFIG_PATH]);

      const {service: fresh} = await load(withCommands([press()]));
      expect(fresh.getVariables().configPath).toEqual([CONFIG_PATH]);
    });

    it('a variable assigned at run time is global (getVariables)', async() => {
      const {service} = await load(withCommands([press()]));
      service.setVariable('x', 5);
      expect(service.getVariables().x).toBe(5);
      expect(() => service.setVariable(5 as any, 1)).toThrow(/key is not a string/u);
    });
  });

  describe('error messages', () => {
    it('names the file part, the path of the first issue and lists other issues', async() => {
      const config = withCommands([{destination: 'pc1', performOnRemote: 'keyPress'}, {destination: 'pc1', unknown: 1}]);
      const error: Error = await load(config).then(() => Error('loaded'), (e: Error) => e);
      expect(error.message).toMatch(/^\[main confg\] .+ at combinations\.0\.commands\.\d/u);
      expect(error.message).toMatch(/\nOther issues:\n- combinations\.0\.commands\./u);
    });

    it('a broken variables file is reported as such', async() => {
      await expect(load(withCommands([press()]), '{"a": ')).rejects.toThrow(/^\[Variables Config\] Invalid JSON/u);
    });

    it('a variables file saved with the old global delays still loads, its delays are dropped', async() => {
      const {service} = await load(withCommands([press()]), {delays: {afterCommand: 460, standardDeviation: 0.4}, x: 1});
      expect(service.getDelays()).toEqual({httpRequest: 6000, httpRequestInit: 3000});
      expect(service.getVariables().x).toBe(1);
    });

    // a cut-off file (e.g. saved in the middle of an edit) must not load as a config with no shortcuts
    it('rejects a file with a jsonc syntax error, with its position', async() => {
      await expect(load('{"ips": {"pc1": "127.0.0.1"},\n "combinations": [')).rejects.toThrow(/^\[main confg\] Invalid JSON: \w+ at line 2, column \d+/u);
    });
  });

  describe('saving variables to the variables file', () => {
    const sleep = async(ms: number): Promise<void> => new Promise(resolve => setTimeout(resolve, ms));

    it('saves once after the save timeout, with the latest values of all variables', async() => {
      const {service, save} = await load(withCommands([press()]), null, 30);
      service.setVariable('a', 1);
      service.setVariable('b', 2);
      service.setVariable('a', 3);
      expect(save).not.toHaveBeenCalled();
      await sleep(80);
      expect(save).toHaveBeenCalledTimes(1);
      expect(save.mock.calls[0][0]).toMatchObject({a: 3, b: 2, configPath: [CONFIG_PATH]});
    });

    it('a failed save is logged, the variable is still set', async() => {
      const logError = jest.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
      try {
        const {service, save} = await load(withCommands([press()]), null, 10);
        save.mockRejectedValue(Error('disk full'));
        service.setVariable('a', 1);
        await sleep(50);
        expect(service.getVariables().a).toBe(1);
        expect(logError).toHaveBeenCalledWith(expect.stringContaining('Unable to save variables because disk full'), expect.anything());
      } finally {
        logError.mockRestore();
      }
    });
  });

  describe('switching config paths', () => {
    it('an empty or missing path keeps the current one', () => {
      const paths = new ConfigsPathService('C:/a.jsonc', 'C:/vars.jsonc');
      paths.setConfigPaths('', undefined);
      expect([paths.configFilePath, paths.variablesFilePath]).toEqual(['C:/a.jsonc', 'C:/vars.jsonc']);
      paths.setConfigPaths('C:/b.jsonc', '');
      expect([paths.configFilePath, paths.variablesFilePath]).toEqual(['C:/b.jsonc', 'C:/vars.jsonc']);
      paths.setConfigPaths(undefined, 'C:/vars2.jsonc');
      expect([paths.configFilePath, paths.variablesFilePath]).toEqual(['C:/b.jsonc', 'C:/vars2.jsonc']);
    });
  });
});
