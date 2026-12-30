import {Injectable, Logger} from '@nestjs/common';
import {BaseLocalHandler} from '@/local/base-local-handler';
import {DelayLocalCommand} from '@/config/types/local/local-commands';
import {UnknownCommand} from '@/config/types/commands';
import {DelayService} from '@/local/delay.service';
import {RandomService} from '@/random/random-service';
import {VariableResolutionService} from '@/local/variable-resolution.service';

@Injectable()
export class DelayLocalHandler extends BaseLocalHandler {
  constructor(
    protected readonly logger: Logger,
    private readonly delayService: DelayService,
    private readonly randomService: RandomService,
    private readonly variableService: VariableResolutionService,
  ) {
    super();
  }

  canHandle(command: UnknownCommand): command is DelayLocalCommand {
    return 'delay' in command;
  }

  async execute(command: DelayLocalCommand): Promise<void> {
    const cmd = this.variableService.replaceVariables(command) as {
      delay: number, deviation?: number, hugeDelay?: number, hugeDelayChance?: number, hugeDelayDeviation?: number,
    };
    let delay = this.randomService.calcDeviation(cmd.delay, cmd.deviation ?? 0);
    if (cmd.hugeDelay && cmd.hugeDelayChance && Math.random() < cmd.hugeDelayChance) {
      delay += this.randomService.calcDeviation(cmd.hugeDelay, cmd.hugeDelayDeviation ?? 0);
    }
    await this.delayService.awaitDelay(delay);
  }
}
