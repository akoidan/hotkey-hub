// Scenarios taken from real configs (examples/config): how combinations behave end to end,
// rather than single commands. Remote calls are mocked like the real http client:
// they take a few ms and reject when the combination is aborted.
import type {TestingModule} from '@nestjs/testing';
import {Test} from '@nestjs/testing';
import {Logger} from '@nestjs/common';
import path from 'path';
import {ShortcutProcessingService} from '@/local/shortcut-processing.service';
import {ClientService} from '@/client/client-service';
import {ConfigService} from '@/config/config-service';
import {ConfigReaderService} from '@/config/config-reader-service';
import {remoteHandlerProviders} from '@/remote/remote-handler-module';
import {VariableResolutionService} from '@/local/variable-resolution.service';
import {CommandLocalHandler} from '@/local/command-local-handler';
import {AsyncStorageModule} from '@/asyncstore/async-storage.module';
import {RandomModule} from '@/random/random.module';
import {SemaphorModule} from '@/semaphor/semaphor.module';
import {DelayService} from '@/local/delay.service';
import {localProviders} from '@/local/local.module';
import {RgbService} from '@/rgb/rgb-service';
import {KeyState} from '@/rgb/rgb-model';
import {ConfigPathClass, ENV} from '@/config/types/config-path';
import {ReloadConfigLocalHandler} from '@/local/implementation/reload-config-local-handler';
import {ReloadVariablesLocalHandler} from '@/local/implementation/reload-variables-local-handler';
import {PromptConfigLocalHandler} from '@/local/implementation/prompt-config-local-handler';
import {EvaluateService} from '@/local/evaluate-serivce';
import {getInfoProviders} from '@/get-info/get-info-module';
import {SAVE_TIMEOUT} from '@/config/config-model';
import {BehaviourEnum, Shortcut} from '@/config/types/shortcut';
import {ShufflePolicy} from '@/config/types/local/local-commands';
import {PROCESS_TOKEN, SET_TIMEOUT_TOKEN} from '@/local/local-model';
import {SemaphorService} from '@/semaphor/semaphor-service';
import {PromptService} from '@/local/prompt.service';

interface Call {
  key: string;
  destination: string;
  op: string; // root combination run id, e.g. "1=k3f"
}

interface Ctx {
  module: TestingModule;
  shortcuts: ShortcutProcessingService;
  config: ConfigService;
  client: ClientService;
  semaphore: SemaphorService;
  calls: Call[];
  keys: () => string[];
  sleeps: number[]; // every delay the combination waited for, in ms
  rgb: jest.Mock;
  configPaths: {setConfigPaths: jest.Mock};
}

const sleep = async(ms: number): Promise<void> => new Promise(resolve => setTimeout(resolve, ms));

const press = (key: string, destination: string = 'this'): any => ({destination, performOnRemote: 'keyPress', variables: {key}});

function comb(shortCut: string, commands: any[], behaviour?: any, delays: {delayBefore?: number, delayAfter?: number} = {delayBefore: 0, delayAfter: 0}): Shortcut {
  return {name: shortCut, shortCut, commands, behaviour, ...delays} as unknown as Shortcut;
}

async function setup(fixture: string = 'scenarios.jsonc'): Promise<Ctx> {
  const sleeps: number[] = [];
  const rgb = jest.fn();
  const configPaths = {
    configFilePath: path.join(__dirname, 'fixtures', fixture),
    variablesFilePath: path.join(__dirname, 'fixtures', 'variables.jsonc'),
    macroFilePath: null!,
    setConfigPaths: jest.fn(),
  };
  const module = await Test.createTestingModule({
    imports: [AsyncStorageModule, RandomModule, SemaphorModule],
    providers: [
      ...remoteHandlerProviders,
      ...localProviders,
      ...getInfoProviders,
      ShortcutProcessingService,
      EvaluateService,
      DelayService,
      VariableResolutionService,
      CommandLocalHandler,
      ConfigService,
      ConfigReaderService,
      Logger,
      {provide: SET_TIMEOUT_TOKEN, useValue: (cb: () => void, ms: number) => {
        sleeps.push(ms);
        return setTimeout(cb, 0);
      }},
      {provide: PROCESS_TOKEN, useValue: {stdin: {}, stdout: {}}},
      {provide: SAVE_TIMEOUT, useValue: -1}, // never write variables file
      {provide: RgbService, useValue: {updateColor: rgb, setup: async() => false}},
      {provide: ConfigPathClass, useValue: configPaths},
      {provide: ENV, useValue: {}},
      {
        provide: ClientService,
        useValue: {
          keyboard: {typeText: jest.fn(), keyPress: jest.fn()},
          mouse: {mouseMoveHuman: jest.fn(), click: jest.fn(), moveLeftClick: jest.fn()},
          window: {focusWindow: jest.fn(), setWindowBounds: jest.fn(), getActiveWindowId: jest.fn(), setWindowActive: jest.fn()},
          process: {launchExe: jest.fn(), killExeByName: jest.fn(), findPidByName: jest.fn(), getProcessInfo: jest.fn()},
          monitor: {getMonitors: jest.fn(), monitorInfo: jest.fn()},
          app: {ping: jest.fn()},
        },
      },
    ],
  }).compile();
  const keyBindingService = {reloadShortcuts: jest.fn()} as any;
  module.get(ReloadConfigLocalHandler).setKeyBindingService(keyBindingService);
  module.get(ReloadVariablesLocalHandler).setKeyBindingService(keyBindingService);
  module.get(PromptConfigLocalHandler).setKeyBindingService(keyBindingService);

  const config = module.get(ConfigService);
  await config.parseConfig();
  const semaphore = module.get(SemaphorService);
  const client = module.get(ClientService);
  const calls: Call[] = [];

  // keyPress that behaves like the http client: takes 2ms, rejects on abort; key "fail" fails
  client.keyboard.keyPress = jest.fn(async(destination: string, data: {keys: string[]}) => {
    const {signal} = semaphore.getAbortController();
    if (signal.aborted) {
      throw Error(String(signal.reason));
    }
    const key = data.keys[0];
    calls.push({key, destination, op: semaphore.getCurrentOperationId().split('-')[0]});
    return new Promise<void>((resolve, reject) => {
      const onAbort = (): void => {
        clearTimeout(timer);
        reject(Error(String(signal.reason)));
      };
      const timer = setTimeout(() => {
        signal.removeEventListener('abort', onAbort);
        if (key === 'fail') {
          reject(Error('fail failed'));
        } else {
          resolve();
        }
      }, 2);
      signal.addEventListener('abort', onAbort, {once: true});
    });
  }) as any;
  sleeps.length = 0; // parseConfig doesn't sleep, but keep the record clean

  return {
    module,
    shortcuts: module.get(ShortcutProcessingService),
    config,
    client,
    semaphore,
    calls,
    keys: () => calls.map(c => c.key),
    sleeps,
    rgb,
    configPaths,
    // eslint-disable-next-line
    ...{keyBindingService},
  } as Ctx & {keyBindingService: {reloadShortcuts: jest.Mock}};
}

const opsOf = (calls: Call[]): string[] => [...new Set(calls.map(c => c.op))];

describe('Scenarios from real configs', () => {
  describe('second press behaviour', () => {
    it('pausable: second press stops the infinite loop, third press starts it again', async() => {
      const t = await setup();
      const c = comb('Alt+2', [{loop: -1, commands: [press('a')]}], BehaviourEnum.pausable);

      const run1 = t.shortcuts.runShortcut(c);
      await sleep(15);
      await t.shortcuts.runShortcut(c); // pause
      await run1;
      const afterPause = t.calls.length;
      expect(afterPause).toBeGreaterThan(0);
      await sleep(15);
      expect(t.calls.length).toBe(afterPause); // nothing runs while paused

      const run2 = t.shortcuts.runShortcut(c); // resume
      await sleep(15);
      expect(t.calls.length).toBeGreaterThan(afterPause);
      await t.shortcuts.runShortcut(c);
      await run2;
    });

    it('restart: second press stops the running one and starts from the beginning', async() => {
      const t = await setup();
      const c = comb('Alt+2', [{loop: 10, commands: [press('a')]}], BehaviourEnum.restart);

      const run1 = t.shortcuts.runShortcut(c);
      await sleep(8);
      const run2 = t.shortcuts.runShortcut(c);
      await Promise.all([run1, run2]);

      const [first, second] = opsOf(t.calls);
      const firstCalls = t.calls.filter(x => x.op === first);
      const secondCalls = t.calls.filter(x => x.op === second);
      expect(firstCalls.length).toBeLessThan(10);
      expect(secondCalls.length).toBe(10);
      // the old run sends nothing once the new one started
      expect(t.calls.lastIndexOf(firstCalls[firstCalls.length - 1])).toBeLessThan(t.calls.indexOf(secondCalls[0]));
    });

    it('restart with groupWith: another shortcut of the group stops the running one and starts itself', async() => {
      // like tyrs-after-ban-rb.jsonc "attack" group: Alt+2 Attack and debuf / Alt+5 Attack w/o necro
      const t = await setup();
      const behaviour = {type: BehaviourEnum.restart, groupWith: 'attack'};
      const attack = comb('Alt+2', [{loop: 10, commands: [press('a')]}], behaviour);
      const attackNoNecro = comb('Alt+5', [{loop: 3, commands: [press('b')]}], behaviour);

      const run1 = t.shortcuts.runShortcut(attack);
      await sleep(8);
      const run2 = t.shortcuts.runShortcut(attackNoNecro);
      await Promise.all([run1, run2]);

      const keys = t.keys().join('');
      expect(keys).toMatch(/^a+bbb$/u); // all "a" before "b", and Alt+5 ran fully
      expect(keys.length).toBeLessThan(13); // Alt+2 didn't finish its 10
    });

    it('pausable with groupWith: another shortcut of the group only stops the running one', async() => {
      // like tyrs-after-ban-rb.jsonc "buff" group: Alt+0 Buff #1 / Alt+- Buff #2
      const t = await setup();
      const behaviour = {type: BehaviourEnum.pausable, groupWith: 'buff'};
      const buff1 = comb('Alt+0', [{loop: -1, commands: [press('a')]}], behaviour);
      const buff2 = comb('Alt+-', [{loop: -1, commands: [press('b')]}], behaviour);

      const run1 = t.shortcuts.runShortcut(buff1);
      await sleep(10);
      await t.shortcuts.runShortcut(buff2);
      await run1;
      const afterStop = t.calls.length;
      await sleep(15);

      expect(t.keys()).not.toContain('b');
      expect(t.calls.length).toBe(afterStop);
    });

    it('stacking (default): pressing again runs the commands again, each run completes in order', async() => {
      const t = await setup();
      const c = comb('Alt+3', [press('a'), press('b'), press('c')]);

      await Promise.all([t.shortcuts.runShortcut(c), t.shortcuts.runShortcut(c)]);

      const ops = opsOf(t.calls);
      expect(ops).toHaveLength(2);
      for (const op of ops) {
        expect(t.calls.filter(x => x.op === op).map(x => x.key)).toEqual(['a', 'b', 'c']);
      }
    });
  });

  describe('transactions', () => {
    it('two combinations using the same transaction never interleave their commands', async() => {
      // like the focusWindow + keyPress transaction on {$ref: destination} in dung*.jsonc
      const t = await setup();
      const a = comb('Alt+4', [{transaction: 'this', commands: [press('a'), press('b')]}]);
      const b = comb('Alt+5', [{transaction: 'this', commands: [press('c'), press('d')]}]);

      await Promise.all([t.shortcuts.runShortcut(a), t.shortcuts.runShortcut(b)]);

      expect(['abcd', 'cdab']).toContain(t.keys().join(''));
    });

    it('transaction name can come from a variable', async() => {
      const t = await setup();
      const a = comb('Alt+4', [
        {assignLocalVariable: 'destination', expression: '"this"'},
        {transaction: {$ref: 'destination'}, commands: [press('a'), press('b')]},
      ]);
      const b = comb('Alt+5', [{transaction: 'this', commands: [press('c'), press('d')]}]);

      await Promise.all([t.shortcuts.runShortcut(a), t.shortcuts.runShortcut(b)]);

      expect(['abcd', 'cdab']).toContain(t.keys().join(''));
    });

    it('a failure inside a transaction releases it for the combination waiting on it', async() => {
      const t = await setup();
      const failing = comb('Alt+4', [{transaction: 'this', commands: [press('fail'), press('skipped')]}]);
      const waiting = comb('Alt+5', [{transaction: 'this', commands: [press('b')]}]);

      const results = await Promise.allSettled([t.shortcuts.runShortcut(failing), t.shortcuts.runShortcut(waiting)]);

      expect(results[0]).toMatchObject({status: 'rejected', reason: {message: 'fail failed'}});
      expect(results[1]).toMatchObject({status: 'fulfilled'});
      expect(t.keys()).toEqual(['fail', 'b']);
    });

    it('a failed command releases the destination for the next combination', async() => {
      const t = await setup();
      await expect(t.shortcuts.runShortcut(comb('Alt+4', [press('fail')]))).rejects.toThrow('fail failed');
      await t.shortcuts.runShortcut(comb('Alt+5', [press('b')]));
      expect(t.keys()).toEqual(['fail', 'b']);
    });
  });

  describe('conditions and variables', () => {
    it('if / else picks the branch from an expression result', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+6', [
        {assignLocalVariable: 'n', expression: '2'},
        {if: 'n > 1', then: [press('a')], else: [press('b')]},
        {if: 'n > 5', then: [press('c')], else: [press('d')]},
        {if: 'n > 5', then: [press('e')]},
      ]));
      expect(t.keys()).toEqual(['a', 'd']);
    });

    it('a global variable assigned by expression is used by a later $ref and kept after the run', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+6', [
        {assignVariable: 'target', expression: '"that"'},
        {destination: {$ref: 'target'}, performOnRemote: 'keyPress', variables: {key: 'a'}},
      ]));
      expect(t.calls).toMatchObject([{destination: 'that', key: 'a'}]);
      expect(t.config.getVariables().target).toBe('that');
    });

    it('$ref resolves array index and object property paths', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+6', [
        {assignLocalVariable: 'pc', expression: '({name: "that", keys: ["x", "y"]})'},
        {destination: {$ref: 'pc.name'}, performOnRemote: 'keyPress', variables: {key: {$ref: 'pc.keys[1]'}}},
        {destination: {$ref: 'multiple[0]'}, performOnRemote: 'keyPress', variables: {key: 'z'}}, // from variables.jsonc
      ]));
      expect(t.calls).toMatchObject([{destination: 'that', key: 'y'}, {destination: 'this', key: 'z'}]);
    });

    it('a loop without commands exits right away, also an infinite one', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+6', [
        {loop: -1, commands: []},
        {loop: 'true', commands: []},
        {loop: 5, commands: []},
        press('after'),
      ]));
      expect(t.keys()).toEqual(['after']);
    });

    it('a counter in a loop condition advances (expression local variable written inside the loop)', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+6', [
        {assignLocalVariable: 'i', expression: '0'},
        {loop: 'i < 3', commands: [press('a'), {assignLocalVariable: 'i', expression: 'i + 1'}]},
      ]));
      expect(t.keys()).toEqual(['a', 'a', 'a']);
    });
  });

  describe('find window then focus it (get -> assignVariable -> $ref)', () => {
    it('pids by name -> windows by pids -> focus the window', async() => {
      const t = await setup();
      t.client.process.findPidByName = jest.fn().mockResolvedValue([11, 22]);
      t.client.process.getProcessInfo = jest.fn(async(_d: string, pid: number) => ({wids: [pid * 10, pid * 10 + 1]})) as any;
      t.client.window.setWindowActive = jest.fn().mockResolvedValue(undefined);

      await t.shortcuts.runShortcut(comb('Alt+7', [
        {destination: 'this', get: 'getPidsByName', variables: {name: 'game.exe'}, assignVariable: 'pids'},
        {destination: 'this', get: 'getWindowsIdByMultiplePids', variables: {pids: {$ref: 'pids'}}, assignVariable: ['w1', 'w2']},
        {destination: 'this', performOnRemote: 'focusWindow', variables: {wid: {$ref: 'w2[0]'}}},
      ]));

      expect(t.client.process.findPidByName).toHaveBeenCalledWith('this', 'game.exe');
      expect(t.config.getVariables()).toMatchObject({pids: [11, 22], w1: [110, 111], w2: [220, 221]});
      expect(t.client.window.setWindowActive).toHaveBeenCalledWith('this', 220);
    });

    it('fails when the number of variables differs from the number of pids', async() => {
      const t = await setup();
      t.client.process.findPidByName = jest.fn().mockResolvedValue([11, 22]);

      await expect(t.shortcuts.runShortcut(comb('Alt+7', [
        {destination: 'this', get: 'getPidsByName', variables: {name: 'game.exe'}, assignVariable: 'pids'},
        {destination: 'this', get: 'getWindowsIdByMultiplePids', variables: {pids: {$ref: 'pids'}}, assignVariable: ['w1']},
      ]))).rejects.toThrow(/different number of variables/u);
    });

    it('focusProcessWindow focuses the first window of the process', async() => {
      const t = await setup();
      t.client.process.getProcessInfo = jest.fn().mockResolvedValue({pid: 11, wids: [110, 111]});
      t.client.window.setWindowActive = jest.fn().mockResolvedValue(undefined);

      await t.shortcuts.runShortcut(comb('Alt+7', [
        {assignLocalVariable: 'pid', expression: '11'},
        {destination: 'this', performOnRemote: 'focusProcessWindow', variables: {pid: {$ref: 'pid'}}},
      ]));

      expect(t.client.process.getProcessInfo).toHaveBeenCalledWith('this', 11);
      expect(t.client.window.setWindowActive).toHaveBeenCalledWith('this', 110);
    });

    it('focusProcessWindow fails for a process without windows', async() => {
      const t = await setup();
      t.client.process.getProcessInfo = jest.fn().mockResolvedValue({pid: 11, wids: []});
      t.client.window.setWindowActive = jest.fn();

      await expect(t.shortcuts.runShortcut(comb('Alt+7', [
        {destination: 'this', performOnRemote: 'focusProcessWindow', variables: {pid: 11}},
      ]))).rejects.toThrow(/process 11 on this, it has no windows/u);
      expect(t.client.window.setWindowActive).not.toHaveBeenCalled();
    });

    it('getProcessInfo assigns the process info to a variable', async() => {
      const t = await setup();
      const info = {pid: 11, parentPid: 1, path: 'C:/game.exe', wids: [110]};
      t.client.process.getProcessInfo = jest.fn().mockResolvedValue(info);

      await t.shortcuts.runShortcut(comb('Alt+7', [
        {destination: 'this', get: 'getProcessInfo', variables: {pid: 11}, assignVariable: 'proc'},
        {destination: 'this', performOnRemote: 'focusWindow', variables: {wid: {$ref: 'proc.wids[0]'}}},
      ]));

      expect(t.client.process.getProcessInfo).toHaveBeenCalledWith('this', 11);
      expect(t.config.getVariables().proc).toEqual(info);
      expect(t.client.window.setWindowActive).toHaveBeenCalledWith('this', 110);
    });
  });

  describe('macros at run time', () => {
    it('a macro calling a macro forwards its variables', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+8', [{macro: 'pressTwice', variables: {destination: 'that', key: 'q'}}]));
      expect(t.calls).toMatchObject([{destination: 'that', key: 'q'}, {destination: 'that', key: 'q'}]);
    });

    it('a macro variable omitted by the caller gets its default', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+8', [
        {macro: 'pressDefault', variables: {}},
        {macro: 'pressDefault', variables: {key: 'f1'}},
      ]));
      expect(t.keys()).toEqual(['enter', 'f1']);
    });

    it('a macro variable passed as $ref is resolved from the caller', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+8', [
        {assignLocalVariable: 'k', expression: '"w"'},
        {macro: 'press', variables: {destination: 'this', key: {$ref: 'k'}}},
      ]));
      expect(t.keys()).toEqual(['w']);
    });

    it('fails when a variable passed to a macro resolves to nothing', async() => {
      const t = await setup();
      await expect(t.shortcuts.runShortcut(comb('Alt+8', [
        {macro: 'press', variables: {destination: 'this', key: {$ref: 'noSuchVariable'}}},
      ]))).rejects.toThrow(/noSuchVariable/u);
      expect(t.calls).toHaveLength(0);
    });

    it('caller local variables are not visible inside a macro', async() => {
      const t = await setup();
      await expect(t.shortcuts.runShortcut(comb('Alt+8', [
        {assignLocalVariable: 'callerLocal', expression: '"x"'},
        {macro: 'readCallerLocal', variables: {}},
      ]))).rejects.toThrow(/callerLocal/u);
    });

    it('macro local variables are gone after the macro returns', async() => {
      const t = await setup();
      await expect(t.shortcuts.runShortcut(comb('Alt+8', [
        {macro: 'setInnerLocal', variables: {}},
        {destination: 'this', performOnRemote: 'keyPress', variables: {key: {$ref: 'innerLocal'}}},
      ]))).rejects.toThrow(/innerLocal/u);
    });
  });

  describe('threads', () => {
    it('one pause stops infinite loops in all threads', async() => {
      // like the pausable "loop inside thread" combinations
      const t = await setup();
      const c = comb('Alt+9', [{threads: [
        {name: 'a', commands: [{loop: -1, commands: [press('a', 'this')]}]},
        {name: 'b', commands: [{loop: -1, commands: [press('b', 'that')]}]},
      ]}], BehaviourEnum.pausable);

      const run = t.shortcuts.runShortcut(c);
      await sleep(15);
      await t.shortcuts.runShortcut(c);
      await run;
      const afterPause = t.calls.length;
      await sleep(15);

      expect(t.keys()).toEqual(expect.arrayContaining(['a', 'b']));
      expect(t.calls.length).toBe(afterPause);
    });

    it('an error in one thread stops the other threads', async() => {
      const t = await setup();
      const c = comb('Alt+9', [{threads: [
        {name: 'a', commands: [press('x', 'this'), press('fail', 'this')]},
        {name: 'b', commands: [{loop: -1, commands: [press('b', 'that')]}]},
      ]}]);

      await expect(t.shortcuts.runShortcut(c)).rejects.toThrow('fail failed');
      const afterFail = t.calls.length;
      await sleep(15);
      expect(t.calls.length).toBe(afterFail);
    });

    it('threads see and update the same local variables', async() => {
      // click.jsonc "wait for done": a waiter thread polls a flag set by a worker thread
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+9', [
        {assignLocalVariable: 'done', expression: 'false'},
        {threads: [
          {name: 'worker', commands: [press('w', 'this'), {assignLocalVariable: 'done', expression: 'true'}]},
          {name: 'waiter', commands: [{loop: '!done', commands: [press('p', 'that')]}, press('after', 'that')]},
        ]},
      ]));
      expect(t.keys()).toContain('w');
      expect(t.keys()[t.keys().length - 1]).toBe('after');
    });
  });

  describe('delays', () => {
    const noRandom = {
      beforeCommand: 30, afterCommand: 40, standardDeviation: 0, commandDeviation: 0,
      randomHugeDelay: 0, randomHugeDelayChance: 0, randomHugeDelayDeviation: 0,
      httpRequest: 1000, httpRequestInit: 1000,
    };

    it('command delay beats combination delay, which beats config delay', async() => {
      const t = await setup();
      jest.spyOn(t.config, 'getDelays').mockReturnValue(noRandom as any);
      const run = async(c: Shortcut): Promise<number[]> => {
        t.sleeps.length = 0;
        await t.shortcuts.runShortcut(c);
        return [...t.sleeps];
      };

      expect(await run(comb('Alt+1', [press('a')], undefined, {}))).toEqual([30, 40]); // config
      expect(await run(comb('Alt+1', [press('a')], undefined, {delayBefore: 10, delayAfter: 20}))).toEqual([10, 20]); // combination
      expect(await run(comb('Alt+1', [{...press('a'), delayBefore: 5}], undefined, {delayBefore: 10, delayAfter: 20}))).toEqual([5, 20]); // command
      expect(await run(comb('Alt+1', [{...press('a'), delayAfter: 0}], undefined, {delayBefore: 10, delayAfter: 20}))).toEqual([10]); // 0 = no wait
    });

    it('combination delays apply to commands inside macros', async() => {
      const t = await setup();
      jest.spyOn(t.config, 'getDelays').mockReturnValue(noRandom as any);
      await t.shortcuts.runShortcut(comb('Alt+1', [{macro: 'pressTwice', variables: {destination: 'this', key: 'a'}}], undefined, {delayBefore: 10, delayAfter: 20}));
      expect(t.sleeps).toEqual([10, 20, 10, 20]);
    });

    it('$ref delays on a remote command are resolved', async() => {
      // like `delayAfter: {"$ref": "delayBetween"}` on keyPress in tyrs-after-ban*.jsonc
      const t = await setup();
      jest.spyOn(t.config, 'getDelays').mockReturnValue(noRandom as any);
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'delayBetween', expression: '700'},
        {assignLocalVariable: 'warmUp', expression: '15'},
        {...press('a'), delayBefore: {$ref: 'warmUp'}, delayAfter: {$ref: 'delayBetween'}},
      ], undefined, {}));
      expect(t.sleeps).toEqual([15, 700]);
    });

    it('$ref delays on a transaction are resolved', async() => {
      const t = await setup();
      jest.spyOn(t.config, 'getDelays').mockReturnValue(noRandom as any);
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'd', expression: '55'},
        {transaction: 'this', delayBefore: {$ref: 'd'}, commands: [press('a')]},
      ], undefined, {}));
      // transaction waits before itself, its delayBefore is also inherited by its commands; after: config
      expect(t.sleeps).toEqual([55, 55, 40]);
    });

    it('$ref delay on a macro call inside a macro is resolved for the called macro commands', async() => {
      const t = await setup();
      jest.spyOn(t.config, 'getDelays').mockReturnValue(noRandom as any);
      await t.shortcuts.runShortcut(comb('Alt+1', [{macro: 'pressThenWait', variables: {wait: 120}}], undefined, {}));
      // key: config before, inherited 120 after; then the called macro waits 120 after itself
      expect(t.sleeps).toEqual([30, 120, 120]);
    });

    it('random huge delay is added to config delays when the chance hits', async() => {
      const t = await setup();
      jest.spyOn(t.config, 'getDelays').mockReturnValue({...noRandom, randomHugeDelay: 500, randomHugeDelayChance: 1} as any);
      await t.shortcuts.runShortcut(comb('Alt+1', [press('a')], undefined, {}));
      expect(t.sleeps).toEqual([530, 540]);
    });

    it('deviation randomizes config and command delays within the range', async() => {
      const t = await setup();
      jest.spyOn(t.config, 'getDelays').mockReturnValue({...noRandom, beforeCommand: 100, standardDeviation: 0.5, commandDeviation: 0.5} as any);
      for (let i = 0; i < 10; i++) {
        await t.shortcuts.runShortcut(comb('Alt+1', [{...press('a'), delayAfter: 200}], undefined, {}));
      }
      const befores = t.sleeps.filter((_, i) => i % 2 === 0);
      const afters = t.sleeps.filter((_, i) => i % 2 === 1);
      expect(befores.every(ms => ms >= 50 && ms <= 150)).toBe(true);
      expect(afters.every(ms => ms >= 100 && ms <= 300)).toBe(true);
      expect(new Set(t.sleeps).size).toBeGreaterThan(2); // actually random
    });
  });

  describe('switching configs', () => {
    it('reloadConfig switches the config path and reloads, also from a variable', async() => {
      const t = await setup() as Ctx & {keyBindingService: {reloadShortcuts: jest.Mock}};
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'cfg', expression: '"other.jsonc"'},
        {reloadConfig: {$ref: 'cfg'}},
      ]));
      expect(t.configPaths.setConfigPaths).toHaveBeenCalledWith('other.jsonc', undefined);
      expect(t.keyBindingService.reloadShortcuts).toHaveBeenCalledTimes(1);
    });

    it('reloadVariables switches only the variables path', async() => {
      const t = await setup() as Ctx & {keyBindingService: {reloadShortcuts: jest.Mock}};
      await t.shortcuts.runShortcut(comb('Alt+1', [{reloadVariables: 'vars.jsonc'}]));
      expect(t.configPaths.setConfigPaths).toHaveBeenCalledWith(undefined, 'vars.jsonc');
      expect(t.keyBindingService.reloadShortcuts).toHaveBeenCalledTimes(1);
    });

    it('promptConfig offers previously loaded configs and loads the selected one', async() => {
      const t = await setup() as Ctx & {keyBindingService: {reloadShortcuts: jest.Mock}};
      t.config.getVariables().configPath = ['C:/cfg/dung2.jsonc', 'C:/cfg/click.jsonc'];
      const ask = jest.spyOn(t.module.get(PromptService), 'ask').mockResolvedValue({configFile: 'C:/cfg/click.jsonc'});

      await t.shortcuts.runShortcut(comb('Alt+end', [{promptConfig: 'Reload config'}]));

      expect(ask).toHaveBeenCalledWith(expect.objectContaining({
        message: 'Reload config',
        choices: [{title: 'dung2', value: 'C:/cfg/dung2.jsonc'}, {title: 'click', value: 'C:/cfg/click.jsonc'}],
      }));
      expect(t.configPaths.setConfigPaths).toHaveBeenCalledWith('C:/cfg/click.jsonc', undefined);
      expect(t.keyBindingService.reloadShortcuts).toHaveBeenCalledTimes(1);
    });

    it('cancelled promptConfig keeps the current config', async() => {
      const t = await setup() as Ctx & {keyBindingService: {reloadShortcuts: jest.Mock}};
      t.config.getVariables().configPath = ['C:/cfg/dung2.jsonc'];
      jest.spyOn(t.module.get(PromptService), 'ask').mockRejectedValue(Error('Prompt cancelled'));

      await expect(t.shortcuts.runShortcut(comb('Alt+end', [{promptConfig: ''}]))).rejects.toThrow('Prompt cancelled');
      expect(t.configPaths.setConfigPaths).not.toHaveBeenCalled();
      expect(t.keyBindingService.reloadShortcuts).not.toHaveBeenCalled();
    });
  });

  describe('try / catch / finally', () => {
    it('a failing command runs catch and finally, then the combination continues', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {try: [press('fail'), press('skipped')], catch: [press('catch')], finally: [press('finally')]},
        press('after'),
      ]));
      expect(t.keys()).toEqual(['fail', 'catch', 'finally', 'after']);
    });

    it('finally runs when try succeeds, catch does not', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {try: [press('a')], catch: [press('catch')], finally: [press('finally')]},
      ]));
      expect(t.keys()).toEqual(['a', 'finally']);
    });
  });

  describe('other', () => {
    it('shuffle random runs every command exactly once, in different orders', async() => {
      const t = await setup();
      const c = comb('Alt+1', [{shuffle: ShufflePolicy.random, commands: [press('a'), press('b'), press('c'), press('d')]}]);
      const orders = new Set<string>();
      for (let i = 0; i < 15; i++) {
        t.calls.length = 0;
        await t.shortcuts.runShortcut(c);
        expect([...t.keys()].sort()).toEqual(['a', 'b', 'c', 'd']);
        orders.add(t.keys().join(''));
      }
      expect(orders.size).toBeGreaterThan(1);
    });

    it('a prompt answer is used by a later if', async() => {
      const t = await setup();
      jest.spyOn(t.module.get(PromptService), 'ask').mockResolvedValue({answer: 'yes'});
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {prompt: {type: 'text', name: 'answer', message: 'Continue?'}},
        {if: 'answer === "yes"', then: [press('y')], else: [press('n')]},
      ]));
      expect(t.keys()).toEqual(['y']);
    });

    it('RGB: key lights while running, turns off after, shows error on failure', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [press('a')]));
      expect(t.rgb.mock.calls).toEqual([['Alt+1', KeyState.ON], ['Alt+1', KeyState.OFF]]);

      t.rgb.mockClear();
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [press('fail')]))).rejects.toThrow();
      expect(t.rgb.mock.calls).toEqual([['Alt+1', KeyState.ON], ['Alt+1', KeyState.ERROR]]);
    });

    it('RGB: key stays on while another run of the same shortcut is still going', async() => {
      const t = await setup();
      const long = comb('Alt+1', [{transaction: null, commands: [press('a', 'this'), press('a', 'this'), press('a', 'this')]}]);
      const short = comb('Alt+1', [press('b', 'that')]);

      await Promise.all([t.shortcuts.runShortcut(long), t.shortcuts.runShortcut(short)]);

      const offs = t.rgb.mock.calls.filter(([, state]) => state === KeyState.OFF);
      expect(offs).toHaveLength(1);
      expect(t.rgb.mock.calls[t.rgb.mock.calls.length - 1]).toEqual(['Alt+1', KeyState.OFF]);
    });
  });
});
