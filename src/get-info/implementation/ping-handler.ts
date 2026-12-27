import {Inject, Injectable, Logger} from '@nestjs/common';
import {AsyncLocalStorage} from 'async_hooks';

import {GetInfoRemoteCommand, PingCommand} from '@/config/types/get-commands/get-commands';
import {GetInfoHandler} from '@/get-info/get-info-handler';
import {ClientService} from '@/client/client-service';
import {ConfigService} from '@/config/config-service';
import {ABORT_CONTROLLER, ASYNC_PROVIDER} from '@/asyncstore/async-storage-const';

@Injectable()
export class PingHandler extends GetInfoHandler {
  constructor(
    clientService: ClientService,
    configService: ConfigService,
    logger: Logger,
    @Inject(ASYNC_PROVIDER)
    private readonly asyncLocalStorage: AsyncLocalStorage<Map<string, any>>,
  ) {
    super(clientService, configService, logger);
  }

  canHandle(command: GetInfoRemoteCommand): command is PingCommand {
    return command.get === 'ping';
  }

  protected async execute(destination: string): Promise<boolean> {
    try {
      await this.clientService.app.ping(destination);
      return true;
    } catch (e: any) {
      // combination was paused/restarted: let abort propagate and stop it, it's not an unreachable host
      if ((this.asyncLocalStorage.getStore()?.get(ABORT_CONTROLLER) as AbortController | undefined)?.signal.aborted) {
        throw e;
      }
      this.logger.error(`Unable ping ${destination}, because of ${e?.message || e}`, e.stack);
      return false;
    }
  }
}
