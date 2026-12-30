import {Injectable, Logger} from '@nestjs/common';
import {BaseLocalHandler, ExecuteOptions} from '@/local/base-local-handler';
import {IfLocalCommand} from '@/config/types/local/local-commands';
import {UnknownCommand} from '@/config/types/commands';
import clc from 'cli-color';
import {EvaluateService} from '@/local/evaluate-serivce';
import {SemaphorService} from '@/semaphor/semaphor-service';

@Injectable()
export class IfLocalHandler extends BaseLocalHandler {
  constructor(
    protected readonly logger: Logger,
    private readonly evaluateService: EvaluateService,
    private readonly semaphoreService: SemaphorService,
  ) {
    super();
  }

  canHandle(command: UnknownCommand): command is IfLocalCommand {
    return 'if' in  (command as IfLocalCommand);
  }

  async execute(
    cmd: IfLocalCommand,
    options: ExecuteOptions,
  ): Promise<void> {
    const ifResult = Boolean(await this.evaluateService.evaluateExpression(cmd.if));
    if (ifResult) {
      this.logger.debug(`If condition evaluated to: ${clc.yellow(String(ifResult))}. Executing if branch`);
      for (let i = 0; i < cmd.then.length; i++) {
        await this.semaphoreService.spawnPromiseChild(`i=${String(i)}`, async() => {
          await this.startChain.handle(cmd.then[i], options);
        });
      }
    } else if (cmd.else) {
      this.logger.debug(`If condition evaluated to: ${clc.yellow(String(ifResult))}. Executing else branch`);
      for (let i = 0; i < cmd.else!.length; i++) {
        await this.semaphoreService.spawnPromiseChild(`e=${String(i)}`, async() => {
          await this.startChain.handle(cmd.else![i], options);
        });
      }
    } else {
      this.logger.debug(`If condition evaluated to: ${clc.yellow(String(ifResult))}. Skipping commands inside`);
    }
  }
}
