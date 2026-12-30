import {Injectable, Logger} from '@nestjs/common';
import {SemaphorService} from '@/semaphor/semaphor-service';
import {BaseLocalHandler, ExecuteOptions} from '@/local/base-local-handler';
import {VariableResolutionService} from '@/local/variable-resolution.service';
import {TransactionLocalCommand} from '@/config/types/local/local-commands';
import {UnknownCommand} from '@/config/types/commands';

@Injectable()
export class TransactionLocalHandler extends BaseLocalHandler {
  constructor(
    private readonly semaphoreService: SemaphorService,
    private readonly variableService: VariableResolutionService,
    protected readonly logger: Logger,
  ) {
    super();
  }

  canHandle(command: UnknownCommand): command is TransactionLocalCommand {
    return 'transaction' in command;
  }

  async execute(
    input: TransactionLocalCommand,
    options: ExecuteOptions,
  ): Promise<void> {
    const preparedInput =  structuredClone(input);
    preparedInput.transaction = this.variableService.getValue(input.transaction);
    const tId: string = options.tId ?? this.semaphoreService.getNewTransactionId();
    await this.semaphoreService.spawnPromiseChild(
      `t=${preparedInput.transaction}=${tId}`,
      async() => {
        try {
          await this.semaphoreService.startTransaction(preparedInput.transaction, tId, input.priority);
          await this.runCommands(input.commands, {...options, tId});
        } finally {
          this.semaphoreService.finishTransaction(preparedInput.transaction, tId);
        }
      },
      '='
    );
  }

  private async runCommands(
    commands: UnknownCommand[],
    options: ExecuteOptions,
  ): Promise<void> {
    for (let i = 0; i < commands.length; i++) {
      await this.semaphoreService.spawnPromiseChild(
        `c=${String(i)}`,
        async() => { // we shouldn't unpack generator here, so transaction can be finished not paused in the middle to avoid deadlock
          await this.startChain.handle(commands[i], options);
        }
      );
      this.logger.verbose('Calling next item from transaction');
    }
  }
}
