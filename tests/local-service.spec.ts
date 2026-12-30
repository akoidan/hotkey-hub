import type {TestingModule,} from '@nestjs/testing';
import {Test,} from '@nestjs/testing';
import {ShortcutProcessingService} from '@/local/shortcut-processing.service';
import {ClientService} from '@/client/client-service';
import {Logger} from '@nestjs/common';
import {ConfigService} from '@/config/config-service';
import {ConfigReaderService} from '@/config/config-reader-service';
import {remoteHandlerProviders} from '@/remote/remote-handler-module';
import {VariableResolutionService} from '@/local/variable-resolution.service';
import {CommandLocalHandler} from '@/local/command-local-handler';
import path from 'path';
import {AsyncStorageModule} from '@/asyncstore/async-storage.module';
import {RandomModule} from '@/random/random.module';
import {SemaphorModule} from '@/semaphor/semaphor.module';
import {DelayService} from '@/local/delay.service';
import {localProviders} from '@/local/local.module';
import {RgbService} from '@/rgb/rgb-service';
import {KeyState, RgbServiceI} from '@/rgb/rgb-model';
import {ConfigPathClass, ENV} from '@/config/types/config-path';
import process from 'node:process';
import {ReloadConfigLocalHandler} from '@/local/implementation/reload-config-local-handler';
import {ReloadVariablesLocalHandler} from '@/local/implementation/reload-variables-local-handler';
import {PromptConfigLocalHandler} from '@/local/implementation/prompt-config-local-handler';
import {EvaluateService} from '@/local/evaluate-serivce';
import {getInfoProviders} from '@/get-info/get-info-module';
import {SAVE_TIMEOUT} from "@/config/config-model";
import {BehaviourEnum} from '@/config/types/shortcut';
import {ShufflePolicy} from '@/config/types/local/local-commands';
import {PROCESS_TOKEN, SET_TIMEOUT_TOKEN} from '@/local/local-model';
import {SemaphorService} from '@/semaphor/semaphor-service';

const globalEnv = {};

async function getTestModule(configFilePath: string): Promise<TestingModule> {
  const rgbStub: RgbServiceI = new class {
    public updateColor(comb: string, hl: KeyState): void {
    }

    public async setup(): Promise<boolean> {
      return false
    }
  }
  const testModule = await Test.createTestingModule({
    imports: [AsyncStorageModule, RandomModule, SemaphorModule],
    providers: [
      ...remoteHandlerProviders,
      ...localProviders,
      ...getInfoProviders,
      ShortcutProcessingService,
      EvaluateService,
      DelayService,
      {provide: SET_TIMEOUT_TOKEN, useValue: (cb: any, originTimeout: number) => {
          setTimeout(cb, 0);
      }},
      {
        provide: PROCESS_TOKEN,
        useValue: {
          stdin: {

          },
          stdout: {

          }
        }, // do not save config at at
      },
      {
        provide: SAVE_TIMEOUT,
        useValue: -1, // do not save config at at
      },
      {
        provide: RgbService,
        useValue: rgbStub
      },
      VariableResolutionService,
      CommandLocalHandler,
      {
        provide: ClientService,
        useValue: {
          keyboard: { typeText: jest.fn(), keyPress: jest.fn() },
          mouse: { mouseMoveHuman: jest.fn(), click: jest.fn(), moveLeftClick: jest.fn() },
          window: { focusWindow: jest.fn(), setWindowBounds: jest.fn(), getActiveWindowId: jest.fn() },
          process: { launchExe: jest.fn(), killExeByName: jest.fn(), killExeById: jest.fn(), findPidsByName: jest.fn() },
          monitor: { getMonitors: jest.fn(), monitorInfo: jest.fn(), getMonitorScaleFactor: jest.fn() },
          app: { ping: jest.fn() }
        },
      },
      {
        provide: ConfigPathClass,
        useValue: {
          configFilePath: path.join(__dirname, 'fixtures', configFilePath),
          variablesFilePath: path.join(__dirname, 'fixtures', 'variables.jsonc'),
          macroFilePath: null!,
          setConfigPaths(config?: string, macro?: string, variable?: string) {
          }
        }
      },
      ConfigService,
      ConfigReaderService,
      {
        provide: ENV,
        useValue: globalEnv,
      },
      Logger,
    ],
  }).compile();
  testModule.get(ReloadConfigLocalHandler).setKeyBindingService({} as any);
  testModule.get(ReloadVariablesLocalHandler).setKeyBindingService({} as any);
  testModule.get(PromptConfigLocalHandler).setKeyBindingService({} as any);
  return testModule;
}

describe('Logic service', () => {
  it('should execute key press remote command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    (clientService.keyboard.keyPress as jest.Mock).mockImplementation(() => Promise.resolve());
    const spyKeyPress = jest.spyOn(clientService.keyboard, 'keyPress');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'keyPress',
          variables: {
            key: 'a',
            holdKeys: ['shift'],
            duration: 100
          }
        },
      ],
      name: 'Key press test',
      shortCut: 'Alt+K',
    });

    expect(spyKeyPress).toHaveBeenCalledWith('this', {
      keys: ['a'],
      holdKeys: ['shift'],
      duration: 100
    });
  });

  it('should move and left click at once with mouseMoveLeftClick', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.mouse.moveLeftClick = jest.fn().mockImplementation();
    clientService.mouse.mouseMoveHuman = jest.fn().mockImplementation();
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'mouseMoveLeftClick',
          variables: {
            x: 100,
            y: 200,
          },
        },
      ],
      name: 'Mouse move left click test',
      shortCut: 'Alt+M',
    });

    expect(clientService.mouse.moveLeftClick).toHaveBeenCalledWith('this', {x: 100, y: 200});
    expect(clientService.mouse.mouseMoveHuman).not.toHaveBeenCalled();
  });

  it('should click the given button with mouseClick', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.mouse.click = jest.fn().mockImplementation();
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {destination: 'this', performOnRemote: 'mouseClick', variables: {button: 'RIGHT'}},
        {destination: 'this', performOnRemote: 'mouseClick', variables: {button: 'MIDDLE'}},
      ],
      name: 'Mouse click test',
      shortCut: 'Alt+M',
    });

    expect(clientService.mouse.click).toHaveBeenNthCalledWith(1, 'this', {button: 'RIGHT'});
    expect(clientService.mouse.click).toHaveBeenNthCalledWith(2, 'this', {button: 'MIDDLE'});
  });

  it('should left click with mouseClick when button or variables are omitted (zod defaults)', async () => {
    // goes through config validation, like a real config: defaults come from the schema, not the handler
    const testModule = await getTestModule('mouse-click.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const configService = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.mouse.click = jest.fn().mockImplementation();
    await configService.parseConfig();

    await shortCutService.runShortcut(configService.getCombinations()[0]);

    expect(clientService.mouse.click).toHaveBeenNthCalledWith(1, 'this', {button: 'LEFT'}); // no variables
    expect(clientService.mouse.click).toHaveBeenNthCalledWith(2, 'this', {button: 'LEFT'}); // variables: {}
    expect(clientService.mouse.click).toHaveBeenNthCalledWith(3, 'this', {button: 'RIGHT'});
    expect(clientService.mouse.click).toHaveBeenCalledTimes(3);
  });

  it('should pass human movement options of mouseMove to the client', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.mouse.mouseMoveHuman = jest.fn().mockImplementation();
    await tyrs.parseConfig();
    const variables = {
      x: 10, y: 20, pixelsPerIteration: 5, delayBetweenIterations: 3,
      destinationRandomX: 2, destinationRandomY: 4, curveIntensity: 0.5, curveIntensityDeviation: 0.1,
    };

    await shortCutService.runShortcut({
      commands: [{destination: 'this', performOnRemote: 'mouseMove', variables}],
      name: 'Mouse move options test',
      shortCut: 'Alt+M',
    });

    expect(clientService.mouse.mouseMoveHuman).toHaveBeenCalledWith('this', variables);
  });

  it('should execute find pids by name remote command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.process.findPidByName = jest.fn().mockImplementation();
    const spyFindPids = jest.spyOn(clientService.process, 'findPidByName');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          get: 'getPidsByName',
          assignVariable: 'pid',
          variables: {
            name: 'notepad.exe'
          },
        },
      ],
      name: 'Find pids test',
      shortCut: 'Alt+F',
    });

    expect(spyFindPids).toHaveBeenCalledWith('this', 'notepad.exe');
  });

  it('should execute kill process by name remote command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.process.killExeByName = jest.fn().mockImplementation();
    const spyKillProcess = jest.spyOn(clientService.process, 'killExeByName');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'killExeByName',
          variables: {
            name: 'notepad.exe'
          },
        },
      ],
      name: 'Kill process test',
      shortCut: 'Alt+K',
    });

    expect(spyKillProcess).toHaveBeenCalledWith('this', 'notepad.exe');
  });

  it('should execute find process windows remote command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.process.getProcessInfo = jest.fn().mockImplementation(() => ({wids: ['123', '456']}));
    const spyGetWindows = jest.spyOn(clientService.process, 'getProcessInfo');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          get: 'getWindowsIdByPid',
          variables: {
            pid: 789,
          },
          assignVariable: 'windowIds',
        },
      ],
      name: 'Find process windows test',
      shortCut: 'Alt+W',
    });

    expect(spyGetWindows).toHaveBeenCalledWith('this', 789);
  });

  it('should execute find processes windows remote command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.process.getProcessInfo = jest.fn()
        .mockImplementationOnce(() => ({wids: [123, 456]}))
        .mockImplementationOnce(() => ({wids: [1235, 124]}));
    const spyGetWindows = jest.spyOn(clientService.process, 'getProcessInfo');
    await tyrs.parseConfig();

    delete tyrs.getVariables()['window1'];
    delete tyrs.getVariables()['window2'];
    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          get: 'getWindowsIdByMultiplePids',
          variables: {
            pids: [789, 101]
          },
          assignVariable: ['window1', 'window2'],
        },
      ],
      name: 'Find processes windows test',
      shortCut: 'Alt+W',
    });

    expect(spyGetWindows).toHaveBeenCalledWith('this', 789);
    expect(spyGetWindows).toHaveBeenCalledWith('this', 101);
    expect(spyGetWindows).toHaveBeenCalledTimes(2);
    expect(tyrs.getVariables()).toHaveProperty('window1', [123, 456]);
    expect(tyrs.getVariables()).toHaveProperty('window2', [1235, 124]);
  });

  it('should execute focus window remote command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.window.setWindowActive = jest.fn().mockImplementation();
    const spyFocusWindow = jest.spyOn(clientService.window, 'setWindowActive');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'focusWindow',
          variables: {
            wid: 789
          },
        },
      ],
      name: 'Focus window test',
      shortCut: 'Alt+F',
    });

    expect(spyFocusWindow).toHaveBeenCalledWith('this', 789);
  });

  it('should execute type text remote command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.keyboard.typeText = jest.fn().mockImplementation();
    const spyTypeText = jest.spyOn(clientService.keyboard, 'typeText');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'typeText',
          variables: {
            text: 'Hello World'
          },
        },
      ],
      name: 'Type text test',
      shortCut: 'Alt+T',
    });

    expect(spyTypeText).toHaveBeenCalledWith('this', {
      text: 'Hello World'
    });
  });

  it('Loop', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.keyboard.keyPress = jest.fn().mockImplementation();
    const spykeyPress = jest.spyOn(clientService.keyboard, 'keyPress');
    await tyrs.parseConfig();
    await shortCutService.runShortcut({
      commands: [
        {
          loop: 3,
          commands: [
            {
              performOnRemote: 'keyPress',
              variables: {
                key: 'a',
              },
              destination: 'that'
            }
          ]
        },
      ],
      delayAfter: 0,
      delayBefore: 200,
      name: 'Tyrs attack each other',
      shortCut: 'Alt+2'
    })
    expect(spykeyPress).toHaveBeenCalledWith('that', {holdKeys: [], keys: ['a']});
    expect(spykeyPress).toHaveBeenCalledTimes(3);
  });


  it('thread', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.mouse.click = jest.fn().mockImplementation();
    clientService.mouse.moveLeftClick = jest.fn().mockImplementation();
    const skyMouseMoveClick = jest.spyOn(clientService.mouse, 'moveLeftClick');
    const skyMouseClick = jest.spyOn(clientService.mouse, 'click');
    await tyrs.parseConfig();
    await shortCutService.runShortcut({
      commands: [
        {
          threads: [
            {
              name: 't1',
              commands: [
                {
                  performOnRemote: 'mouseMoveLeftClick',
                  variables: {
                    x: 537,
                    y: 123,
                  },
                  destination: 'that'
                }
              ]
            },
            {
              name: 't2',
              commands: [
                {
                  performOnRemote: 'mouseClick',
                  destination: 'that',
                  variables: {button: 'LEFT'}, // inline combinations skip zod, so no schema defaults here
                }
              ]
            }
          ]
        }
      ],
      delayAfter: 0,
      delayBefore: 200,
      name: 'Tyrs attack each other',
      shortCut: 'Alt+2'
    })
    expect(skyMouseMoveClick).toHaveBeenCalledWith('that', {x: 537, y: 123});
    expect(skyMouseClick).toHaveBeenCalledWith('that', {'button': 'LEFT'});
  });


  it('should keyPress client call', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.keyboard.keyPress = jest.fn().mockImplementation();
    const spykeyPress = jest.spyOn(clientService.keyboard, 'keyPress');
    await tyrs.parseConfig();
    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'keyPress',
          variables: {
            key: 'f6',
          },
        },
      ],
      name: 'test1',
      shortCut: 'Alt+c',
    });
    expect(spykeyPress).toHaveBeenCalledWith('this', {holdKeys: [], keys: ['f6']});
  });

  it('should launch exe client call', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.process.createProcess = jest.fn().mockImplementation();
    const spyLaucnhExe = jest.spyOn(clientService.process, 'createProcess');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'launchExe',
          variables: {
            arguments: ['/s', '/t', '0'],
            path: 'C:\\Windows\\System32\\shutdown.exe',
            waitTimeout: 1000,
          },
        },
      ],
      name: 'Launch exe test',
      shortCut: 'Alt+F11',
    });

    expect(spyLaucnhExe).toHaveBeenCalledWith('this', {
      arguments: ['/s', '/t', '0'],
      waitTimeout: 1000,
      path: 'C:\\Windows\\System32\\shutdown.exe'
    }, {timeout: 2000});
  });

  it('should call macro exe client call', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.process.killExeByPid = jest.fn().mockImplementation();
    const spyLaucnhExe = jest.spyOn(clientService.process, 'killExeByPid');
    await tyrs.parseConfig();
    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'killExeByPid',
          variables: {
            pid: 123,
          }
        },
      ],
      name: 'Launch exe test',
      shortCut: 'Alt+F11',
    });
    expect(spyLaucnhExe).toHaveBeenCalledWith('this', 123);
  });


  it('should resolve variables in commands', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const configService = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    const variableService = testModule.get<VariableResolutionService>(VariableResolutionService);

    clientService.keyboard.typeText = jest.fn().mockImplementation();
    const spyTypeText = jest.spyOn(clientService.keyboard, 'typeText');

    // Set up environment variable
    (globalEnv as any)['login'] = 'testuser123';

    await configService.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'typeText',
          variables: {
            text: {
              $ref: 'login'
            }
          },
        },
      ],
      name: 'variable-test',
      shortCut: 'Alt+2',
    });

    expect(spyTypeText).toHaveBeenCalledWith('this', {text: 'testuser123'});

    // Clean up
    delete process.env.login;
  });

  it('should handle complex macro with delays', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const configService = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.keyboard.typeText = jest.fn().mockImplementation();
    clientService.keyboard.keyPress = jest.fn().mockImplementation();
    const spyTypeText = jest.spyOn(clientService.keyboard, 'typeText');
    const spyKeyPress = jest.spyOn(clientService.keyboard, 'keyPress');

    await configService.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          macro: 'typeLoginPassword',
          variables: {
            destination: 'this',
            login: 'testuser',
            delayAfter: 200
          }
        }
      ],
      name: 'macro-delay-test',
      shortCut: 'Alt+3',
    });

    expect(spyTypeText).toHaveBeenCalledWith('this', {text: 'testuser', keyDelay: 100, keyDelayDeviation: 0.1,});
    expect(spyKeyPress).toHaveBeenCalledWith('this', {holdKeys: [], keys: ['tab']});
    expect(spyKeyPress).toHaveBeenCalledWith('this', {holdKeys: [], keys: ['enter']});
  });

  it('should execute get active window command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.window.getActiveWindowInfo = jest.fn().mockImplementation();
    const spyGetActiveWindow = jest.spyOn(clientService.window, 'getActiveWindowInfo');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          get: 'getActiveWindow',
          assignVariable: 'activeWindow',
        },
      ],
      name: 'Get active window test',
      shortCut: 'Alt+A',
    });

    expect(spyGetActiveWindow).toHaveBeenCalledWith('this');
    expect(tyrs.getVariables()).toHaveProperty('activeWindow');
  });

  it('should execute get monitors command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.monitor.getMonitors = jest.fn().mockImplementation();
    const spyGetMonitors = jest.spyOn(clientService.monitor, 'getMonitors');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          get: 'getMonitors',
          assignVariable: 'monitors',
        },
      ],
      name: 'Get monitors test',
      shortCut: 'Alt+M',
    });

    expect(spyGetMonitors).toHaveBeenCalledWith('this');
    expect(tyrs.getVariables()).toHaveProperty('monitors');
  });

  it('should execute get monitor info command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.monitor.getMonitorInfo = jest.fn().mockImplementation();
    const spyGetMonitorInfo = jest.spyOn(clientService.monitor, 'getMonitorInfo');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          get: 'getMonitorInfo',
          assignVariable: 'monitorInfo',
          variables: {
            mid: 0
          },
        },
      ],
      name: 'Get monitor info test',
      shortCut: 'Alt+I',
    });

    expect(spyGetMonitorInfo).toHaveBeenCalledWith('this', 0);
    expect(tyrs.getVariables()).toHaveProperty('monitorInfo');
  });

  it('should execute get window command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.window.getWindowInfo = jest.fn().mockImplementation();
    const spyGetWindow = jest.spyOn(clientService.window, 'getWindowInfo');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          get: 'getWindow',
          assignVariable: 'windowInfo',
          variables: {
            wid: 123456
          },
        },
      ],
      name: 'Get window test',
      shortCut: 'Alt+W',
    });

    expect(spyGetWindow).toHaveBeenCalledWith('this', 123456);
    expect(tyrs.getVariables()).toHaveProperty('windowInfo');
  });

  it('should execute ping command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.app.ping = jest.fn().mockImplementation();
    const spyPing = jest.spyOn(clientService.app, 'ping');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          get: 'ping',
          assignVariable: 'pingResult',
        },
      ],
      name: 'Ping test',
      shortCut: 'Alt+P',
    });

    expect(spyPing).toHaveBeenCalledWith('this');
    expect(tyrs.getVariables()).toHaveProperty('pingResult');
  });

  it('should execute mouse move remote command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.mouse.mouseMoveHuman = jest.fn().mockImplementation();
    const spyMouseMove = jest.spyOn(clientService.mouse, 'mouseMoveHuman');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'mouseMove',
          variables: {
            x: 300,
            y: 400,
            pixelsPerIteration: 15,
          },
        },
      ],
      name: 'Mouse move test',
      shortCut: 'Alt+V',
    });

    expect(spyMouseMove).toHaveBeenCalledWith('this', {
      x: 300,
      y: 400,
      pixelsPerIteration: 15
    });
  });

  it('should execute set keyboard layout remote command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.keyboard.setLayout = jest.fn().mockImplementation();
    const spySetLayout = jest.spyOn(clientService.keyboard, 'setLayout');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'setKeyboardLayout',
          variables: {
            layout: 'us'
          },
        },
      ],
      name: 'Set keyboard layout test',
      shortCut: 'Alt+L',
    });

    expect(spySetLayout).toHaveBeenCalledWith('this', {
      layout: 'us'
    });
  });

  it('should execute set window bounds remote command', async () => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const tyrs = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    clientService.window.setWindowProperties = jest.fn().mockImplementation();
    const spySetWindowBounds = jest.spyOn(clientService.window, 'setWindowProperties');
    await tyrs.parseConfig();

    await shortCutService.runShortcut({
      commands: [
        {
          destination: 'this',
          performOnRemote: 'setWindowBounds',
          variables: {
            wid: 123456,
            bounds: {
              x: 100,
              y: 200,
              width: 800,
              height: 600
            }
          },
        },
      ],
      name: 'Set window bounds test',
      shortCut: 'Alt+B',
    });

    expect(spySetWindowBounds).toHaveBeenCalledWith('this', 123456, {
      bounds: {
        x: 100,
        y: 200,
        width: 800,
        height: 600
      }
    });
  });

  it('should not execute command when pause fires while blocked on destination mutex', async () => {
    // vibe coded tests to checkk if pausable command that has infinitive loop
    // can be bugged when other commands stack on top of this one and we press unpause
    // but the infinitive loop can be still ran, when abortController is not handled properly
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const configService = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    await configService.parseConfig();

    // First call holds the mutex (blocker shortcut); any further call would be the bug
    let releaseMutex!: () => void;
    clientService.keyboard.keyPress = jest.fn()
      .mockImplementationOnce(() => new Promise<void>(resolve => { releaseMutex = resolve; }))
      .mockResolvedValue(undefined);
    const spyKeyPress = jest.spyOn(clientService.keyboard, 'keyPress');

    const pausableShortcut = {
      commands: [{
        destination: 'this',
        performOnRemote: 'keyPress' as const,
        variables: {key: 'a'},
      }],
      behaviour: BehaviourEnum.pausable,
      delayAfter: 0,
      delayBefore: 0,
      name: 'pausable-mutex-test',
      shortCut: 'Alt+P',
    };

    // Run a separate stacking shortcut first — it acquires the mutex and holds it
    // because its keyPress mock blocks until we call releaseMutex()
    const blockerPromise = shortCutService.runShortcut({
      commands: [{destination: 'this', performOnRemote: 'keyPress' as const, variables: {key: 'b'}}],
      delayAfter: 0,
      delayBefore: 0,
      name: 'blocker',
      shortCut: 'Alt+B',
    });

    // Wait for the blocker to enter keyPress and hold the mutex
    await new Promise(resolve => setTimeout(resolve, 10));

    // First press of pausable shortcut — blocks at startTransaction waiting for the mutex
    const pausablePromise = shortCutService.runShortcut(pausableShortcut);

    // Wait for it to reach and block inside startTransaction
    await new Promise(resolve => setTimeout(resolve, 10));

    // Second press (pause) — fires abort on the pausable shortcut
    await shortCutService.runShortcut(pausableShortcut);

    // Release the blocker mutex — bug: pausable shortcut proceeds to keyPress despite abort
    releaseMutex();
    await Promise.all([blockerPromise, pausablePromise]);

    // keyPress should be called exactly once (by the blocker), not by the aborted pausable
    expect(spyKeyPress).toHaveBeenCalledTimes(1);
  });

  it('should alternate order on every run with shuffle reverse', async() => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const configService = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    await configService.parseConfig();
    clientService.keyboard.keyPress = jest.fn().mockResolvedValue(undefined);

    const keyPress = (key: string) => ({destination: 'this', performOnRemote: 'keyPress' as const, variables: {key}});
    const shortcut = {
      commands: [{shuffle: ShufflePolicy.reverse, commands: [keyPress('a'), keyPress('b'), keyPress('c')]}],
      delayAfter: 0,
      delayBefore: 0,
      name: 'shuffle-reverse',
      shortCut: 'Alt+R',
    };

    const runs: string[] = [];
    for (let i = 0; i < 4; i++) {
      (clientService.keyboard.keyPress as jest.Mock).mockClear();
      await shortCutService.runShortcut(shortcut);
      runs.push((clientService.keyboard.keyPress as jest.Mock).mock.calls.map(c => (c[1] as {keys: string[]}).keys[0]).join(''));
    }

    expect(runs).toEqual(['cba', 'abc', 'cba', 'abc']);
    expect(shortcut.commands[0].commands.map(c => c.variables.key)).toEqual(['a', 'b', 'c']); // config not mutated
  });

  it('should pass combination delayBefore/delayAfter to commands inside transaction null', async() => {
    const testModule = await getTestModule('config-fixture.jsonc');
    const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
    const configService = testModule.get<ConfigService>(ConfigService);
    const clientService = testModule.get<ClientService>(ClientService);
    const delayService = testModule.get<DelayService>(DelayService);
    await configService.parseConfig();
    clientService.keyboard.keyPress = jest.fn().mockResolvedValue(undefined);
    const spyDelay = jest.spyOn(delayService, 'awaitDelay');

    await shortCutService.runShortcut({
      commands: [{transaction: null as unknown as string /* schema allows null, type cast says string */, commands: [{destination: 'this', performOnRemote: 'keyPress' as const, variables: {key: 'a'}}]}],
      delayBefore: 111,
      delayAfter: 222,
      name: 'transaction-null-delays',
      shortCut: 'Alt+D',
    });

    expect(spyDelay).toHaveBeenCalledWith(111, undefined, 'before', 'command');
    expect(spyDelay).toHaveBeenCalledWith(222, undefined, 'after', 'command');
  });

  describe('pause (abort) handling', () => {
    // Mock for a client call that is in flight when the user pauses:
    // like the real http client, it stays pending until the combination's abort signal fires
    function pendingUntilAbort(semaphoreService: SemaphorService): () => Promise<never> {
      return () => {
        const {signal} = semaphoreService.getAbortController();
        return new Promise<never>((_, reject) => {
          signal.addEventListener('abort', () => reject(Error(String(signal.reason))), {once: true});
        });
      };
    }

    const waitForRun = async(): Promise<void> => new Promise(resolve => setTimeout(resolve, 10));

    it('should not run catch, finally or following commands when paused inside try', async() => {
      const testModule = await getTestModule('config-fixture.jsonc');
      const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
      const configService = testModule.get<ConfigService>(ConfigService);
      const clientService = testModule.get<ClientService>(ClientService);
      const semaphoreService = testModule.get<SemaphorService>(SemaphorService);
      await configService.parseConfig();
      clientService.keyboard.keyPress = jest.fn()
        .mockImplementationOnce(pendingUntilAbort(semaphoreService))
        .mockResolvedValue(undefined);

      const keyPress = (key: string) => ({destination: 'this', performOnRemote: 'keyPress' as const, variables: {key}});
      const shortcut = {
        commands: [
          {try: [keyPress('try')], catch: [keyPress('catch')], finally: [keyPress('finally')]},
          keyPress('after'),
        ],
        behaviour: BehaviourEnum.pausable,
        delayAfter: 0,
        delayBefore: 0,
        name: 'pause-in-try',
        shortCut: 'Alt+T',
      };

      const run = shortCutService.runShortcut(shortcut);
      await waitForRun();
      await shortCutService.runShortcut(shortcut); // pause
      await run;

      expect(clientService.keyboard.keyPress).toHaveBeenCalledTimes(1); // only the 'try' one
    });

    it('should not treat pause during ping as unreachable host', async() => {
      const testModule = await getTestModule('config-fixture.jsonc');
      const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
      const configService = testModule.get<ConfigService>(ConfigService);
      const clientService = testModule.get<ClientService>(ClientService);
      const semaphoreService = testModule.get<SemaphorService>(SemaphorService);
      await configService.parseConfig();
      clientService.app.ping = jest.fn().mockImplementationOnce(pendingUntilAbort(semaphoreService));
      clientService.keyboard.keyPress = jest.fn().mockResolvedValue(undefined);

      const shortcut = {
        commands: [
          {destination: 'this', get: 'ping' as const, assignVariable: 'alive'},
          {destination: 'this', performOnRemote: 'keyPress' as const, variables: {key: 'after'}},
        ],
        behaviour: BehaviourEnum.pausable,
        delayAfter: 0,
        delayBefore: 0,
        name: 'pause-in-ping',
        shortCut: 'Alt+G',
      };

      const run = shortCutService.runShortcut(shortcut);
      await waitForRun();
      await shortCutService.runShortcut(shortcut); // pause
      await run;

      expect(configService.getVariables()).not.toHaveProperty('alive');
      expect(clientService.keyboard.keyPress).not.toHaveBeenCalled();
    });

    it('should be able to pause infinite loop of local-only commands', async() => {
      const testModule = await getTestModule('config-fixture.jsonc');
      const shortCutService = testModule.get<ShortcutProcessingService>(ShortcutProcessingService);
      const configService = testModule.get<ConfigService>(ConfigService);
      await configService.parseConfig();

      const shortcut = {
        commands: [
          {assignLocalVariable: 'i', expression: '0'},
          {loop: 'true', commands: [{assignLocalVariable: 'i', expression: 'i + 1'}]},
        ],
        behaviour: BehaviourEnum.pausable,
        delayAfter: 0,
        delayBefore: 0,
        name: 'pause-local-loop',
        shortCut: 'Alt+L',
      };

      // without yielding in the loop this timer never fires and the whole test process hangs
      const run = shortCutService.runShortcut(shortcut);
      await waitForRun();
      await shortCutService.runShortcut(shortcut); // pause
      await expect(run).resolves.toBeUndefined();
    });
  });

});
