import {Injectable, Logger} from '@nestjs/common';
import {BaseLocalHandler} from '@/local/base-local-handler';
import {UnknownCommand} from '@/config/types/commands';
import {PromptLocalCommand, PromptQuestion} from '@/config/types/local/prompt-local-command';
import {PromptObject} from 'prompts';
import {ConfigService} from '@/config/config-service';
import {VariableResolutionService} from '@/local/variable-resolution.service';
import {PromptService} from '@/local/prompt.service';


@Injectable()
export class PromptLocalHandler extends BaseLocalHandler {
  constructor(
    protected readonly logger: Logger,
    private readonly variableService: VariableResolutionService,
    private readonly configService: ConfigService,
    private readonly promptService: PromptService,
  ) {
    super();
  }

  canHandle(command: UnknownCommand): command is PromptLocalCommand {
    return 'prompt' in (command as PromptLocalCommand);
  }

  async execute(
    comb: PromptLocalCommand,
  ): Promise<void> {
    const question = this.variableService.replaceVarsReqursively(structuredClone(comb.prompt)) as PromptQuestion;
    const res = await this.promptService.ask(question as PromptObject);
    // eslint-disable-next-line guard-for-in
    for (const k in res) {
      this.configService.setVariable(k, res[k], true);
    }
  }
}
