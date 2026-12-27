import {Inject, Injectable, Logger} from '@nestjs/common';
import {UnknownCommand} from '@/config/types/commands';
import {ConfigPath, ConfigPathClass} from '@/config/types/config-path';
import {VariableResolutionService} from '@/local/variable-resolution.service';
import {ReloadConfigLocalCommand} from '@/config/types/local/reload-config-local-command';
import {BaseLocalHandler} from '@/local/base-local-handler';
import {KeybindingService} from '@/local/keybinding-service';

@Injectable()
export class ReloadConfigLocalHandler extends BaseLocalHandler {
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

  canHandle(command: UnknownCommand): command is ReloadConfigLocalCommand {
    return 'reloadConfig' in command;
  }

  public async execute(input: ReloadConfigLocalCommand): Promise<void> {
    if (!this.keyBindingService) {
      throw Error('Module not loaded, keybinding service required');
    }
    this.configsPathService.setConfigPaths(this.variableService.getValue(input.reloadConfig), undefined);
    await this.keyBindingService.reloadShortcuts();
  }
}
