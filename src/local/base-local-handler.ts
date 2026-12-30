import {Injectable, Logger} from '@nestjs/common';
import {UnknownCommand} from '@/config/types/commands';

/** Passed from a parent command (combination, macro, transaction...) to every nested command */
export interface ExecuteOptions {
  /** Id of the parent transaction, a nested transaction with the same name continues it instead of waiting for itself */
  tId?: string;
}

@Injectable()
export abstract class BaseLocalHandler {
  protected startChain: BaseLocalHandler = null!;
  protected abstract readonly logger: Logger;
  private next: BaseLocalHandler | null = null;

  setNext(handler: BaseLocalHandler, startChain: BaseLocalHandler): BaseLocalHandler {
    this.next = handler;
    this.startChain = startChain;
    return handler;
  }

  abstract canHandle(command: UnknownCommand): boolean;

  abstract execute(
    input: UnknownCommand,
    options: ExecuteOptions,
  ): Promise<void>

  public async handle(
    input: UnknownCommand,
    options: ExecuteOptions,
  ): Promise<void> {
    if (this.canHandle(input)) {
      this.logger.verbose(`Running ${JSON.stringify(input)}`);
      try {
        await this.execute(input, options);
      } catch (e: any) {
        this.logger.verbose(`Failed to run ${JSON.stringify(input)}`);
        throw e;
      }
    } else if (this.next) {
      await this.next.handle(input, options);
    } else {
      throw new Error(`No handler found for command type: ${JSON.stringify(input)}`);
    }
  }
}
