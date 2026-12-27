import {Inject, Injectable, Logger} from '@nestjs/common';
import {basename} from 'path';
import {UnknownCommand} from '@/config/types/commands';
import {ConfigPath, ConfigPathClass} from '@/config/types/config-path';
import {VariableResolutionService} from '@/local/variable-resolution.service';
import {ConfigService} from '@/config/config-service';
import {PromptService} from '@/local/prompt.service';
import {PromptConfigLocalCommand} from '@/config/types/local/prompt-config-local-command';
import {BaseLocalHandler} from '@/local/base-local-handler';
import {KeybindingService} from '@/local/keybinding-service';


@Injectable()
export class PromptConfigLocalHandler extends BaseLocalHandler {
  private keyBindingService: KeybindingService | null = null;

  constructor(
    protected readonly logger: Logger,
    private readonly variableService: VariableResolutionService,
    private readonly configService: ConfigService,
    private readonly promptService: PromptService,
    @Inject(ConfigPathClass)
    private readonly configsPathService: ConfigPath,
  ) {
    super();
  }

  public setKeyBindingService(keyBindingService: KeybindingService): void {
    this.keyBindingService = keyBindingService;
  }

  canHandle(command: UnknownCommand): command is PromptConfigLocalCommand {
    return 'promptConfig' in command;
  }

  public async execute(input: PromptConfigLocalCommand): Promise<void> {
    if (!this.keyBindingService) {
      throw Error('Module not loaded, keybinding service required');
    }
    const configPaths = this.configService.getVariables().configPath;
    if (!Array.isArray(configPaths) || configPaths.length === 0) {
      throw Error('No configs to select from, configPath variable is empty');
    }
    const message = this.variableService.getValue(input.promptConfig) || 'Select config file';
    const res = await this.promptService.ask({
      type: 'select',
      name: 'configFile',
      message,
      choices: configPaths.map(value => ({title: basename(value).replace(/\.jsonc?$/u, ''), value})),
    });
    this.configsPathService.setConfigPaths(res['configFile'] as string, undefined);
    await this.keyBindingService.reloadShortcuts();
  }
}
