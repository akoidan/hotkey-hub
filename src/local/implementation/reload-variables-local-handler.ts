import {Inject, Injectable, Logger} from '@nestjs/common';
import {UnknownCommand} from '@/config/types/commands';
import {ConfigPath, ConfigPathClass} from '@/config/types/config-path';
import {VariableResolutionService} from '@/local/variable-resolution.service';
import {ReloadVariablesLocalCommand} from '@/config/types/local/reload-variables-local-command';
import {BaseLocalHandler} from '@/local/base-local-handler';
import {KeybindingService} from '@/local/keybinding-service';

@Injectable()
export class ReloadVariablesLocalHandler extends BaseLocalHandler {
  private keyBindingService: KeybindingService | null = null;

  constructor(
    protected readonly logger: Logger,
    private readonly variableService: VariableResolutionService,
    @Inject(ConfigPathClass)
    private readonly configsPathService: ConfigPath,
  ) {
    super();
  }

  public setKeyBindingService(keyBindingService: KeybindingService): void {
    this.keyBindingService = keyBindingService;
  }

  canHandle(command: UnknownCommand): command is ReloadVariablesLocalCommand {
    return 'reloadVariables' in command;
  }

  public async execute(input: ReloadVariablesLocalCommand): Promise<void> {
    if (!this.keyBindingService) {
      throw Error('Module not loaded, keybinding service required');
    }
    this.configsPathService.setConfigPaths(undefined, this.variableService.getValue(input.reloadVariables));
    await this.keyBindingService.reloadShortcuts();
  }
}
