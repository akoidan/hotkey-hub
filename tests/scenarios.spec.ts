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
  data: {keys: string[], holdKeys?: string[], duration?: number}; // what was sent to the client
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
  env: Record<string, string>; // environment variables, the last place a $ref is looked up
  keyBindingService: {reloadShortcuts: jest.Mock};
}

const sleep = async(ms: number): Promise<void> => new Promise(resolve => setTimeout(resolve, ms));

const press = (key: string, destination: string = 'this'): any => ({destination, performOnRemote: 'keyPress', variables: {key}});

function comb(shortCut: string, commands: any[], behaviour?: any): Shortcut {
  return {name: shortCut, shortCut, commands, behaviour} as unknown as Shortcut;
}

async function setup(fixture: string = 'scenarios.jsonc'): Promise<Ctx> {
  const sleeps: number[] = [];
  const rgb = jest.fn();
  const env: Record<string, string> = {};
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
      {provide: ENV, useValue: env},
      {
        provide: ClientService,
        useValue: {
          keyboard: {typeText: jest.fn(), keyPress: jest.fn()},
          mouse: {mouseMoveHuman: jest.fn(), click: jest.fn(), moveLeftClick: jest.fn()},
          window: {focusWindow: jest.fn(), setWindowBounds: jest.fn(), getActiveWindowId: jest.fn(), setWindowActive: jest.fn()},
          process: {createProcess: jest.fn(), killExeByName: jest.fn(), findPidByName: jest.fn(), getProcessInfo: jest.fn()},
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
  client.keyboard.keyPress = jest.fn(async(destination: string, data: Call['data']) => {
    const {signal} = semaphore.getAbortController();
    if (signal.aborted) {
      throw Error(String(signal.reason));
    }
    const key = data.keys[0];
    calls.push({key, destination, data, op: semaphore.getCurrentOperationId().split('-')[0]});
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
    env,
    keyBindingService,
  };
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

    it('waiting transactions run by priority, lower number first, the same priority in arrival order', async() => {
      const t = await setup();
      const tx = (name: string, priority: number | undefined, keys: string[]): Promise<void> => t.shortcuts.runShortcut(
        comb(`Alt+${name}`, [{transaction: 'this', priority, commands: keys.map(k => press(k))}]),
      );
      const holder = tx('1', undefined, ['h1', 'h2', 'h3', 'h4', 'h5']);
      while (!t.keys().includes('h1')) {
        await sleep(1); // the holder has the lock
      }
      const queued: Promise<void>[] = [];
      for (const [name, priority] of [['2', 5], ['3', undefined], ['4', 1], ['5', 5], ['6', 0]] as const) {
        queued.push(tx(name, priority, [`p${name}`]));
        await sleep(1); // arrive one after another
      }
      expect(t.keys()).not.toContain('p2'); // all of them are still waiting
      await Promise.all([holder, ...queued]);
      // default priority is 0: p3 (0) and p6 (0) in arrival order, then p4 (1), then p2 and p5 (5) in arrival order
      expect(t.keys().filter(k => k.startsWith('p'))).toEqual(['p3', 'p6', 'p4', 'p2', 'p5']);
    });

    it('a waiting transaction stopped by pause leaves the queue, the others still run by priority', async() => {
      const t = await setup();
      const run = (name: string, priority: number, keys: string[], behaviour?: any): Promise<void> => t.shortcuts.runShortcut(
        comb(`Alt+${name}`, [{transaction: 'this', priority, commands: keys.map(k => press(k))}], behaviour),
      );
      const holder = run('1', 0, ['h1', 'h2', 'h3', 'h4', 'h5']);
      while (!t.keys().includes('h1')) {
        await sleep(1);
      }
      const low = run('2', 9, ['low']);
      await sleep(1);
      const paused = comb('Alt+3', [{transaction: 'this', priority: 1, commands: [press('paused')]}], BehaviourEnum.pausable);
      const pausedRun = t.shortcuts.runShortcut(paused);
      await sleep(1);
      const high = run('4', 0, ['high']);
      await sleep(1);
      void t.shortcuts.runShortcut(paused); // second press stops the waiting one
      await Promise.allSettled([holder, low, pausedRun, high]);
      expect(t.keys().filter(k => !k.startsWith('h') || k === 'high')).toEqual(['high', 'low']);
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
    it('delay command waits the given time, 0 doesn\'t wait', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [press('a'), {delay: 50}, press('b'), {delay: 0}]));
      expect(t.sleeps).toEqual([50]);
      expect(t.keys()).toEqual(['a', 'b']);
    });

    it('remote commands and macros don\'t wait on their own', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [press('a'), {macro: 'pressTwice', variables: {destination: 'this', key: 'b'}}]));
      expect(t.sleeps).toEqual([]);
    });

    it('every delay field can come from a variable', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'wait', expression: '70'},
        {assignLocalVariable: 'huge', expression: '500'},
        {assignLocalVariable: 'chance', expression: '1'},
        {delay: {$ref: 'wait'}, hugeDelay: {$ref: 'huge'}, hugeDelayChance: {$ref: 'chance'}},
      ]));
      expect(t.sleeps).toEqual([570]);
    });

    it('delay can reference a whole delay object, changed at run time, fields next to it override it', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignVariable: 'globalDelay', expression: '({delay: 100, hugeDelay: 500, hugeDelayChance: 1})'},
        {delay: {$ref: 'globalDelay'}},
        {assignVariable: 'globalDelay.delay', expression: 'globalDelay.delay * 2'},
        {delay: {$ref: 'globalDelay'}},
        {delay: {$ref: 'globalDelay'}, hugeDelayChance: 0},
      ]));
      expect(t.sleeps).toEqual([600, 700, 200]);
    });

    it('a shortcut changing the global delay (Alt+PageUp) changes the delay inside macros', async() => {
      const t = await setup();
      t.config.setVariable('globalDelay', {delay: 460});
      const run = comb('Alt+1', [{macro: 'pressThenGlobalDelay'}]);
      await t.shortcuts.runShortcut(run);
      await t.shortcuts.runShortcut(comb('alt+page_up', [{assignVariable: 'globalDelay.delay', expression: 'Math.round(globalDelay.delay*1.5)'}]));
      await t.shortcuts.runShortcut(run);
      expect(t.sleeps).toEqual([460, 690]);
    });

    it('a macro variable can be the delay', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [{macro: 'pressThenWait', variables: {wait: 120}}]));
      expect(t.sleeps).toEqual([120]);
      expect(t.keys()).toEqual(['x']);
    });

    it('huge delay is added only when the chance hits', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {delay: 100, hugeDelay: 500, hugeDelayChance: 1},
        {delay: 100, hugeDelay: 500, hugeDelayChance: 0},
        {delay: 100, hugeDelay: 500},
      ]));
      expect(t.sleeps).toEqual([600, 100, 100]);
    });

    it('deviation and hugeDelayDeviation randomize within the range', async() => {
      const t = await setup();
      for (let i = 0; i < 10; i++) {
        await t.shortcuts.runShortcut(comb('Alt+1', [{delay: 100, deviation: 0.5}, {delay: 0, hugeDelay: 200, hugeDelayChance: 1, hugeDelayDeviation: 0.5}]));
      }
      const delays = t.sleeps.filter((_, i) => i % 2 === 0);
      const huge = t.sleeps.filter((_, i) => i % 2 === 1);
      expect(delays.every(ms => ms >= 50 && ms <= 150)).toBe(true);
      expect(huge.every(ms => ms >= 100 && ms <= 300)).toBe(true);
      expect(new Set(t.sleeps).size).toBeGreaterThan(2); // actually random
    });
  });

  describe('locks', () => {
    it('remote commands don\'t lock their PC: two presses to the same PC run at the same time', async() => {
      const t = await setup();
      let running = 0;
      let maxRunning = 0;
      const keyPress = t.client.keyboard.keyPress;
      t.client.keyboard.keyPress = jest.fn(async(...args: Parameters<typeof keyPress>) => {
        running++;
        maxRunning = Math.max(maxRunning, running);
        try {
          return await keyPress(...args);
        } finally {
          running--;
        }
      });
      await Promise.all([t.shortcuts.runShortcut(comb('Alt+1', [press('a')])), t.shortcuts.runShortcut(comb('Alt+2', [press('b')]))]);
      expect(maxRunning).toBe(2);
    });

    it('a transaction named after the PC keeps other transactions with that name waiting until its delay is over', async() => {
      const t = await setup();
      const first = comb('Alt+1', [{transaction: 'this', commands: [press('a'), {delay: 100}, press('c')]}]);
      await Promise.all([
        t.shortcuts.runShortcut(first),
        t.shortcuts.runShortcut(comb('Alt+2', [{transaction: 'this', commands: [press('b')]}])),
      ]);
      expect(t.keys()).toEqual(['a', 'c', 'b']);

      // a command outside of the transaction isn't locked, it doesn't wait for the delay
      t.calls.length = 0;
      await Promise.all([t.shortcuts.runShortcut(first), t.shortcuts.runShortcut(comb('Alt+2', [press('b')]))]);
      expect(t.keys().indexOf('b')).toBeLessThan(t.keys().indexOf('c'));
    });
  });

  describe('switching configs', () => {
    it('reloadConfig switches the config path and reloads, also from a variable', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'cfg', expression: '"other.jsonc"'},
        {reloadConfig: {$ref: 'cfg'}},
      ]));
      expect(t.configPaths.setConfigPaths).toHaveBeenCalledWith('other.jsonc', undefined);
      expect(t.keyBindingService.reloadShortcuts).toHaveBeenCalledTimes(1);
    });

    it('reloadVariables switches only the variables path', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [{reloadVariables: 'vars.jsonc'}]));
      expect(t.configPaths.setConfigPaths).toHaveBeenCalledWith(undefined, 'vars.jsonc');
      expect(t.keyBindingService.reloadShortcuts).toHaveBeenCalledTimes(1);
    });

    it('promptConfig offers previously loaded configs and loads the selected one', async() => {
      const t = await setup();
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
      const t = await setup();
      t.config.getVariables().configPath = ['C:/cfg/dung2.jsonc'];
      jest.spyOn(t.module.get(PromptService), 'ask').mockRejectedValue(Error('Prompt cancelled'));

      await expect(t.shortcuts.runShortcut(comb('Alt+end', [{promptConfig: ''}]))).rejects.toThrow('Prompt cancelled');
      expect(t.configPaths.setConfigPaths).not.toHaveBeenCalled();
      expect(t.keyBindingService.reloadShortcuts).not.toHaveBeenCalled();
    });

    it('promptConfig with an empty message uses the default one', async() => {
      const t = await setup();
      t.config.getVariables().configPath = ['C:/cfg/dung2.jsonc'];
      const ask = jest.spyOn(t.module.get(PromptService), 'ask').mockResolvedValue({configFile: 'C:/cfg/dung2.jsonc'});
      await t.shortcuts.runShortcut(comb('Alt+end', [{promptConfig: ''}]));
      expect(ask).toHaveBeenCalledWith(expect.objectContaining({message: 'Select config file'}));
    });

    it('promptConfig fails without previously loaded configs, nothing is asked', async() => {
      const t = await setup();
      t.config.getVariables().configPath = [];
      const ask = jest.spyOn(t.module.get(PromptService), 'ask');
      await expect(t.shortcuts.runShortcut(comb('Alt+end', [{promptConfig: ''}]))).rejects.toThrow(/No configs to select from/u);
      expect(ask).not.toHaveBeenCalled();
      expect(t.keyBindingService.reloadShortcuts).not.toHaveBeenCalled();
    });

    it('reloadConfig / reloadVariables with an empty string reload the current files', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [{reloadConfig: ''}, {reloadVariables: ''}]));
      // an empty path keeps the current one (tested on ConfigsPathService in config-validation.spec)
      expect(t.configPaths.setConfigPaths.mock.calls).toEqual([['', undefined], [undefined, '']]);
      expect(t.keyBindingService.reloadShortcuts).toHaveBeenCalledTimes(2);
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
      const long = comb('Alt+1', [press('a', 'this'), press('a', 'this'), press('a', 'this')]);
      const short = comb('Alt+1', [press('b', 'that')]);

      await Promise.all([t.shortcuts.runShortcut(long), t.shortcuts.runShortcut(short)]);

      const offs = t.rgb.mock.calls.filter(([, state]) => state === KeyState.OFF);
      expect(offs).toHaveLength(1);
      expect(t.rgb.mock.calls[t.rgb.mock.calls.length - 1]).toEqual(['Alt+1', KeyState.OFF]);
    });
  });

  describe('remote commands: what is sent to the client', () => {
    it('keyPress: key and holdKeys accept one key or a list, duration is passed as is', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {destination: 'this', performOnRemote: 'keyPress', variables: {key: ['a', 'b']}},
        {destination: 'this', performOnRemote: 'keyPress', variables: {key: 'c', holdKeys: 'control'}},
        {destination: 'this', performOnRemote: 'keyPress', variables: {key: 'd', holdKeys: ['shift', 'alt'], duration: 120}},
      ]));
      expect(t.calls.map(c => c.data)).toEqual([
        {keys: ['a', 'b'], holdKeys: [], duration: undefined},
        {keys: ['c'], holdKeys: ['control'], duration: undefined},
        {keys: ['d'], holdKeys: ['shift', 'alt'], duration: 120},
      ]);
    });

    it('keyPress from a config: no holdKeys and no duration by default', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(t.config.getCombinations().find(c => c.shortCut === 'Alt+p')!);
      expect(t.calls.map(c => c.data)).toEqual([{keys: ['a'], holdKeys: [], duration: undefined}]);
    });

    it('launchExe: schema defaults are sent, request timeout is waitTimeout + 1s, pid goes to assignVariable', async() => {
      const t = await setup();
      (t.client.process.createProcess as jest.Mock).mockResolvedValue({pid: 4242});
      await t.shortcuts.runShortcut(t.config.getCombinations().find(c => c.shortCut === 'Alt+l')!);
      expect(t.client.process.createProcess).toHaveBeenCalledWith(
        'that',
        {path: 'C:/game.exe', arguments: [], waitTillFinish: false, waitTimeout: 300},
        {timeout: 1300},
      );
      expect(t.config.getVariables().pid).toBe(4242);
    });

    it('a command no handler knows fails the combination with the command in the message', async() => {
      const t = await setup();
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [{destination: 'this', performOnRemote: 'explode', variables: {}}])))
        .rejects.toThrow(/No handler found for command type: .*explode/u);
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [{destination: 'this', get: 'getNothing', assignVariable: 'x'}])))
        .rejects.toThrow(/No handler found for command type: .*getNothing/u);
    });

    it('get with a list of variables fails when the response is not a list', async() => {
      const t = await setup();
      t.client.window.getActiveWindowInfo = jest.fn().mockResolvedValue({wid: 77});
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [
        {destination: 'this', get: 'getActiveWindow', assignVariable: ['a', 'b']},
      ]))).rejects.toThrow(/since response is not an array/u);
    });

    it('get with a list of variables fails when the response has another length', async() => {
      const t = await setup();
      t.client.process.findPidByName = jest.fn().mockResolvedValue([11, 22, 33]);
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [
        {destination: 'this', get: 'getPidsByName', variables: {name: 'game.exe'}, assignVariable: ['a', 'b']},
      ]))).rejects.toThrow(/since different length/u);
      expect(t.config.getVariables().a).toBeUndefined();
    });

    it('get destination can come from a variable', async() => {
      const t = await setup();
      t.client.process.findPidByName = jest.fn().mockResolvedValue([11]);
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'pc', expression: '"that"'},
        {destination: {$ref: 'pc'}, get: 'getPidsByName', variables: {name: 'game.exe'}, assignVariable: 'pids'},
      ]));
      expect(t.client.process.findPidByName).toHaveBeenCalledWith('that', 'game.exe');
      expect(t.config.getVariables().pids).toEqual([11]);
    });

    it('keyPress: durationDeviation randomizes duration as a fraction, it is ignored without duration', async() => {
      const t = await setup();
      const random = jest.spyOn(Math, 'random');
      const run = async(variables: object): Promise<void> => t.shortcuts.runShortcut(comb('Alt+1', [
        {destination: 'this', performOnRemote: 'keyPress', variables: {key: 'a', ...variables}},
      ]));
      random.mockReturnValue(1); // max deviation up
      await run({duration: 100, durationDeviation: 0.5});
      random.mockReturnValue(0); // max deviation down
      await run({duration: 100, durationDeviation: 0.5});
      await run({durationDeviation: 0.5});
      random.mockRestore();
      expect(t.calls.map(c => c.data.duration)).toEqual([150, 50, undefined]);
    });

    it('setWindowBounds: bounds can be one $ref to an object', async() => {
      const t = await setup();
      t.client.window.setWindowProperties = jest.fn();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'b', expression: '({x: 1, y: 2, width: 300, height: 400})'},
        {destination: 'this', performOnRemote: 'setWindowBounds', variables: {wid: 5, bounds: {$ref: 'b'}}},
      ]));
      expect(t.client.window.setWindowProperties).toHaveBeenCalledWith('this', 5, {bounds: {x: 1, y: 2, width: 300, height: 400}});
    });
  });

  describe('errors', () => {
    it('a failing command stops the combination: later commands do not run and the run rejects', async() => {
      const t = await setup();
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [press('a'), press('fail'), press('b')]))).rejects.toThrow('fail failed');
      expect(t.keys()).toEqual(['a', 'fail']);
    });

    it('try without catch swallows the error and the combination continues', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [{try: [press('fail'), press('skipped')]}, press('after')]));
      expect(t.keys()).toEqual(['fail', 'after']);
    });

    it('an error inside catch still runs finally, then fails the combination', async() => {
      const t = await setup();
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [
        {try: [press('fail')], catch: [press('fail')], finally: [press('finally')]},
        press('after'),
      ]))).rejects.toThrow('fail failed');
      expect(t.keys()).toEqual(['fail', 'fail', 'finally']);
    });

    it('nested try: the inner catch handles the error, the outer catch does not run', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {try: [{try: [press('fail')], catch: [press('inner')]}, press('next')], catch: [press('outer')]},
      ]));
      expect(t.keys()).toEqual(['fail', 'inner', 'next']);
    });

    it('a pausable combination that failed starts again on the next press (not treated as a pause)', async() => {
      const t = await setup();
      const c = comb('Alt+1', [press('fail')], BehaviourEnum.pausable);
      await expect(t.shortcuts.runShortcut(c)).rejects.toThrow('fail failed');
      await expect(t.shortcuts.runShortcut(c)).rejects.toThrow('fail failed');
      expect(t.keys()).toEqual(['fail', 'fail']);
    });

    it('a restart combination that failed runs fully on the next press', async() => {
      const t = await setup();
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [press('fail')], BehaviourEnum.restart))).rejects.toThrow();
      await t.shortcuts.runShortcut(comb('Alt+1', [press('a'), press('b')], BehaviourEnum.restart));
      expect(t.keys()).toEqual(['fail', 'a', 'b']);
    });
  });

  describe('loops, conditions, threads', () => {
    it('a numeric loop runs exactly that many times', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [{loop: 3, commands: [press('a'), press('b')]}]));
      expect(t.keys().join('')).toBe('ababab');
    });

    it('loop: 0 runs nothing, the combination continues', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [{loop: 0, commands: [press('a')]}, press('after')]));
      expect(t.keys()).toEqual(['after']);
    });

    it('a loop condition is checked before every iteration, a false one runs nothing', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'go', expression: 'false'},
        {loop: 'go', commands: [press('never')]},
        {assignLocalVariable: 'left', expression: '2'},
        {loop: 'left > 0', commands: [press('a'), {assignLocalVariable: 'left', expression: 'left - 1'}]},
      ]));
      expect(t.keys()).toEqual(['a', 'a']);
    });

    it('if accepts any truthy / falsy value, not only booleans', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {if: '0', then: [press('zero')]},
        {if: '""', then: [press('empty')]},
        {if: 'null', then: [press('null')]},
        {if: '"text"', then: [press('text')]},
        {if: '[]', then: [press('array')]},
      ]));
      expect(t.keys()).toEqual(['text', 'array']);
    });

    it('threads on different destinations run at the same time, each keeps its own order', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [{threads: [
        {name: 'a', commands: [press('a1', 'this'), press('a2', 'this'), press('a3', 'this')]},
        {name: 'b', commands: [press('b1', 'that'), press('b2', 'that'), press('b3', 'that')]},
      ]}, press('after')]));
      const keys = t.keys();
      expect(keys.filter(k => /^a\d$/u.test(k))).toEqual(['a1', 'a2', 'a3']);
      expect(keys.filter(k => /^b\d$/u.test(k))).toEqual(['b1', 'b2', 'b3']);
      expect(keys.indexOf('b1')).toBeLessThan(keys.indexOf('a3')); // interleaved, not one after another
      expect(keys[keys.length - 1]).toBe('after'); // threads command finishes when all threads finish
    });
  });

  describe('composite commands inside a transaction keep its lock (no deadlock, no interleaving)', () => {
    const wrap = {
      loop: (cmd: any) => ({loop: 2, commands: [cmd]}),
      if: (cmd: any) => ({if: 'true', then: [cmd]}),
      else: (cmd: any) => ({if: 'false', then: [], else: [cmd]}),
      try: (cmd: any) => ({try: [cmd]}),
      catch: (cmd: any) => ({try: [press('fail')], catch: [cmd]}),
      finally: (cmd: any) => ({try: [], finally: [cmd]}),
      threads: (cmd: any) => ({threads: [{commands: [cmd]}, {commands: [cmd]}]}),
      shuffle: (cmd: any) => ({shuffle: ShufflePolicy.random, commands: [cmd, cmd]}),
      macro: () => ({macro: 'press', variables: {destination: 'this', key: 'a'}}),
    };

    it.each(Object.keys(wrap))('%s', async(name) => {
      const t = await setup();
      const inTransaction = comb('Alt+1', [{transaction: 'this', commands: [press('a'), wrap[name as keyof typeof wrap](press('a')), press('a')]}]);
      const other = comb('Alt+2', [press('o')]);

      const done = Promise.all([t.shortcuts.runShortcut(inTransaction), t.shortcuts.runShortcut(other)]).then(() => 'done');
      expect(await Promise.race([done, sleep(1000).then(() => 'deadlock')])).toBe('done');
      // the other combination's press on the same destination is never in the middle of the transaction
      expect(t.keys().join('').replace(/fail/gu, '')).toMatch(/^(o?a+o?)$/u);
    });
  });

  describe('variables', () => {
    it('a local variable hides a global one with the same name, the global stays unchanged', async() => {
      const t = await setup();
      t.config.getVariables().shadow = 'global';
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {destination: 'this', performOnRemote: 'keyPress', variables: {key: {$ref: 'shadow'}}},
        {assignLocalVariable: 'shadow', expression: '"local"'},
        {destination: 'this', performOnRemote: 'keyPress', variables: {key: {$ref: 'shadow'}}},
        {if: 'shadow === "local"', then: [press('expression sees local')]},
      ]));
      expect(t.keys()).toEqual(['global', 'local', 'expression sees local']);
      expect(t.config.getVariables().shadow).toBe('global');
    });

    it('local variables do not survive the run, global ones do', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'temp', expression: '1'},
        {assignVariable: 'kept', expression: '2'},
      ]));
      expect(t.config.getVariables().kept).toBe(2);
      expect('temp' in t.config.getVariables()).toBe(false);
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [{if: 'temp === 1', then: []}]))).rejects.toThrow(/temp/u);
    });

    it('assignVariable inside a macro is visible to the caller after the macro', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {macro: 'setGlobal', variables: {}},
        {destination: 'this', performOnRemote: 'keyPress', variables: {key: {$ref: 'fromMacro'}}},
      ]));
      expect(t.keys()).toEqual(['m']);
    });

    it('a macro variable changed inside the macro is seen by its later commands, also by expressions', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [{macro: 'changeOwnVariable', variables: {key: 'a'}}]));
      expect(t.keys()).toEqual(['a2']);
    });

    it('assignVariable with a dotted name changes a property of a global object', async() => {
      const t = await setup();
      t.config.getVariables().pc = {window: {id: 1}, name: 'main'};
      await t.shortcuts.runShortcut(comb('Alt+1', [{assignVariable: 'pc.window.id', expression: '42'}]));
      expect(t.config.getVariables().pc).toEqual({window: {id: 42}, name: 'main'});
    });

    it('the variable name for assignVariable can come from a $ref', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'target', expression: '"chosen"'},
        {assignVariable: {$ref: 'target'}, expression: '7'},
      ]));
      expect(t.config.getVariables().chosen).toBe(7);
    });

    it('$ref falls back to environment variables, config variables win over them', async() => {
      const t = await setup();
      t.env.REMOTE_PC = 'that';
      t.env.multiple = 'from env';
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {destination: {$ref: 'REMOTE_PC'}, performOnRemote: 'keyPress', variables: {key: {$ref: 'multiple[1]'}}},
      ]));
      expect(t.calls).toMatchObject([{destination: 'that', key: 'that'}]); // multiple = ["this", "that"] in variables.jsonc
    });

    it('an unknown $ref fails the command with the variable name, nothing is sent', async() => {
      const t = await setup();
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [
        {destination: {$ref: 'nowhere'}, performOnRemote: 'keyPress', variables: {key: 'a'}},
      ]))).rejects.toThrow(/Unable to replace env variable nowhere/u);
      expect(t.calls).toHaveLength(0);
    });

    it('a variable that exists but is undefined or null resolves, instead of failing as unknown', async() => {
      const t = await setup();
      t.config.getVariables().empty = null;
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'nothing', expression: 'undefined'},
        {assignLocalVariable: 'both', expression: '[nothing, empty]'},
        {if: 'both[0] === undefined && both[1] === null', then: [press('ok')]},
      ]));
      expect(t.keys()).toEqual(['ok']);
    });

    it('print logs the evaluated expression, with local and global variables', async() => {
      const t = await setup();
      const log = jest.spyOn(Logger.prototype, 'log').mockImplementation(() => undefined); // every handler has its own Logger instance
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'n', expression: '20'},
        {print: '`n=${n + 1}, pc=${multiple[0]}`'},
      ]));
      expect(log).toHaveBeenCalledWith('n=21, pc=this');
      log.mockRestore();
    });

    it('prompt stores every answer as a global variable, its question can use variables', async() => {
      const t = await setup();
      const ask = jest.spyOn(t.module.get(PromptService), 'ask').mockResolvedValue({login: 'bob', count: 3});
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'who', expression: '"tank"'},
        {prompt: {type: 'text', name: 'login', message: {$ref: 'who'}}},
      ]));
      expect(ask).toHaveBeenCalledWith(expect.objectContaining({message: 'tank'}));
      expect(t.config.getVariables()).toMatchObject({login: 'bob', count: 3});
    });

    it('the whole prompt question can be one $ref', async() => {
      const t = await setup();
      const ask = jest.spyOn(t.module.get(PromptService), 'ask').mockResolvedValue({answer: 'yes'});
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'q', expression: '({type: "text", name: "answer", message: "Continue?"})'},
        {prompt: {$ref: 'q'}},
      ]));
      expect(ask).toHaveBeenCalledWith({type: 'text', name: 'answer', message: 'Continue?'});
      expect(t.config.getVariables().answer).toBe('yes');
    });

    it('a cancelled prompt fails the combination, later commands do not run', async() => {
      const t = await setup();
      jest.spyOn(t.module.get(PromptService), 'ask').mockRejectedValue(Error('Prompt cancelled'));
      await expect(t.shortcuts.runShortcut(comb('Alt+1', [
        {prompt: {type: 'text', name: 'answer', message: 'Continue?'}},
        press('after'),
      ]))).rejects.toThrow('Prompt cancelled');
      expect(t.keys()).toEqual([]);
    });

    it('variables named like JS keywords (var, function, ...) can be used in expressions', async() => {
      const t = await setup();
      t.config.getVariables().var = 5;
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'function', expression: 'var + 1'},
        {if: 'function === 6', then: [press('ok')]},
      ]));
      expect(t.keys()).toEqual(['ok']);
    });

    it('$ref inside nested arrays and objects of command variables is resolved', async() => {
      const t = await setup();
      await t.shortcuts.runShortcut(comb('Alt+1', [
        {assignLocalVariable: 'k', expression: '"b"'},
        {assignLocalVariable: 'mods', expression: '["shift"]'},
        {destination: 'this', performOnRemote: 'keyPress', variables: {key: ['a', {$ref: 'k'}], holdKeys: {$ref: 'mods'}}},
      ]));
      expect(t.calls.map(c => c.data)).toEqual([{keys: ['a', 'b'], holdKeys: ['shift'], duration: undefined}]);
    });
  });
});
