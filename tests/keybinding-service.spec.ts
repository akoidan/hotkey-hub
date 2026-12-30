// How shortcuts from a config become OS hotkeys: registration, reload, client version check.
// KeybindingService is built directly with stubs, so every native call can be checked.
import {Logger} from '@nestjs/common';
import {KeybindingService} from '@/local/keybinding-service';
import type {ConfigService} from '@/config/config-service';
import type {ClientService} from '@/client/client-service';
import type {ShortcutProcessingService} from '@/local/shortcut-processing.service';
import type {INativeModule} from '@/native/native-model';
import type {Shortcut} from '@/config/types/shortcut';

interface Ctx {
  service: KeybindingService;
  combinations: Shortcut[];
  registerHotkey: jest.Mock;
  unregisterHotkey: jest.Mock;
  ping: jest.Mock;
  runShortcut: jest.Mock;
  logError: jest.SpyInstance;
  press(index: number): void;
}

const comb = (shortCut: string, name: string = shortCut): Shortcut => ({name, shortCut, commands: []} as unknown as Shortcut);

function setup(version: string = '3.6.1', clientVersion: string | null = '3.0.0'): Ctx {
  const combinations: Shortcut[] = [];
  const callbacks: (() => void)[] = [];
  let nextId = 100;
  const registerHotkey = jest.fn((_key: string, _mods: string[], cb: () => void): number => {
    callbacks.push(cb);
    return nextId++;
  });
  const unregisterHotkey = jest.fn();
  const ping = jest.fn().mockResolvedValue({status: 'ok', version: clientVersion ?? undefined});
  const runShortcut = jest.fn().mockResolvedValue(undefined);
  const config = {
    getCombinations: (): Shortcut[] => combinations,
    getIps: (): Record<string, string> => ({pc1: '10.0.0.1', pc2: '10.0.0.2'}),
    getDelays: (): object => ({httpRequestInit: 500}),
    parseConfig: jest.fn().mockResolvedValue(undefined),
    printShortcuts: jest.fn(),
    getName: (): string => 'test',
  } as unknown as ConfigService;
  const client = {app: {ping}} as unknown as ClientService;
  const native = {registerHotkey, unregisterHotkey, setWindowTitle: jest.fn()} as unknown as INativeModule;
  const processing = {runShortcut} as unknown as ShortcutProcessingService;
  const logError = jest.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
  const service = new KeybindingService(new Logger(), version, config, client, processing, native);
  return {
    service, combinations, registerHotkey, unregisterHotkey, ping, runShortcut, logError,
    press: (index: number): void => callbacks[index](),
  };
}

afterEach(() => jest.restoreAllMocks());

describe('KeybindingService', () => {
  describe('registering', () => {
    it('passes the main key and the modifiers lower-cased, modifiers sorted', async() => {
      const t = setup();
      t.combinations.push(comb('Shift+Control+F1'), comb('Alt+1'));
      await t.service.registerShortcuts();
      expect(t.registerHotkey.mock.calls.map(([key, mods]) => [key, mods])).toEqual([
        ['f1', ['control', 'shift']],
        ['1', ['alt']],
      ]);
    });

    it('a hotkey press runs its shortcut; a failing run is logged, not thrown', async() => {
      const t = setup();
      const shortcut = comb('Alt+1');
      t.combinations.push(shortcut);
      await t.service.registerShortcuts();
      t.runShortcut.mockRejectedValueOnce(Error('boom'));
      t.press(0);
      await new Promise(resolve => setImmediate(resolve));
      expect(t.runShortcut).toHaveBeenCalledWith(shortcut);
      expect(t.logError).toHaveBeenCalledWith(expect.objectContaining({message: 'boom'}));
    });

    it('wraps a native registration error with the shortcut name', async() => {
      const t = setup();
      t.registerHotkey.mockImplementationOnce(() => {
        throw Error('key is taken');
      });
      t.combinations.push(comb('Alt+1'));
      await expect(t.service.registerShortcuts()).rejects.toThrow('Unable to register Alt+1 because key is taken');
    });

    it('unregisterShortcuts releases every registered hotkey', async() => {
      const t = setup();
      t.combinations.push(comb('Alt+1'), comb('Alt+2'));
      await t.service.registerShortcuts();
      t.service.unregisterShortcuts();
      expect(t.unregisterHotkey.mock.calls).toEqual([[100], [101]]);
    });
  });

  describe('registering again (config reload)', () => {
    it('keeps the OS hotkey of a shortcut that is still there and runs its new body', async() => {
      const t = setup();
      t.combinations.push(comb('Alt+1', 'old'));
      await t.service.registerShortcuts();
      const updated = comb('alt+1', 'new');
      t.combinations.splice(0, 1, updated);
      await t.service.registerShortcuts();
      expect(t.registerHotkey).toHaveBeenCalledTimes(1);
      expect(t.unregisterHotkey).not.toHaveBeenCalled();
      t.press(0);
      expect(t.runShortcut).toHaveBeenCalledWith(updated);
    });

    it('a modifier order change is the same hotkey', async() => {
      const t = setup();
      t.combinations.push(comb('Alt+Shift+1'));
      await t.service.registerShortcuts();
      t.combinations.splice(0, 1, comb('Shift+Alt+1'));
      await t.service.registerShortcuts();
      expect(t.registerHotkey).toHaveBeenCalledTimes(1);
      expect(t.unregisterHotkey).not.toHaveBeenCalled();
    });

    it('unregisters shortcuts that are gone and registers new ones', async() => {
      const t = setup();
      t.combinations.push(comb('Alt+1'), comb('Alt+2'));
      await t.service.registerShortcuts();
      t.combinations.splice(0, 2, comb('Alt+2'), comb('Alt+3'));
      await t.service.registerShortcuts();
      expect(t.unregisterHotkey.mock.calls).toEqual([[100]]);
      expect(t.registerHotkey.mock.calls.map(([key]) => key)).toEqual(['1', '2', '3']);
      t.service.unregisterShortcuts();
      expect(t.unregisterHotkey.mock.calls).toEqual([[100], [101], [102]]);
    });

    it('reloadShortcuts parses the config before registering', async() => {
      const t = setup();
      const order: string[] = [];
      const config = (t.service as unknown as {configService: {parseConfig: jest.Mock}}).configService;
      config.parseConfig.mockImplementation(async() => {
        order.push('parse');
        t.combinations.push(comb('Alt+1'));
      });
      t.registerHotkey.mockImplementation(() => {
        order.push('register');
        return 1;
      });
      await t.service.reloadShortcuts();
      expect(order).toEqual(['parse', 'register']);
    });
  });

  describe('client version check', () => {
    it('pings every client with the init timeout before registering anything', async() => {
      const t = setup();
      t.combinations.push(comb('Alt+1'));
      await t.service.registerShortcuts();
      expect(t.ping.mock.calls).toEqual([['pc1', {timeout: 500}], ['pc2', {timeout: 500}]]);
    });

    it('accepts any client with the same major version', async() => {
      const t = setup('3.6.1', '3.0.9');
      await expect(t.service.registerShortcuts()).resolves.toBeUndefined();
    });

    it('rejects a client with another major version, nothing is registered', async() => {
      const t = setup('3.6.1', '2.9.0');
      t.combinations.push(comb('Alt+1'));
      await expect(t.service.registerShortcuts()).rejects.toThrow('Unsupported client version 2.9.0, expected 3.x.x');
      expect(t.registerHotkey).not.toHaveBeenCalled();
    });

    it('treats a client without a version as 1.x.x', async() => {
      const t = setup('3.6.1', null);
      await expect(t.service.registerShortcuts()).rejects.toThrow('Unsupported client version 1.x.x, expected 3.x.x');
    });
  });
});
