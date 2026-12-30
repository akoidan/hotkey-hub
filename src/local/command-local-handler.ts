import {Injectable, Logger} from '@nestjs/common';

import {VariableResolutionService} from '@/local/variable-resolution.service';
import {CommandRemoteHandler} from '@/remote/command-remote-handler';
import {BaseLocalHandler} from '@/local/base-local-handler';
import {RemoteCommand} from '@/config/types/remote/remote-commands';

@Injectable()
export class CommandLocalHandler extends BaseLocalHandler {
  constructor(
    private readonly variableService: VariableResolutionService,
    protected readonly logger: Logger,
    private readonly comandHandler: CommandRemoteHandler,
  ) {
    super();
  }

  canHandle(command: RemoteCommand): command is RemoteCommand {
    return 'performOnRemote' in command;
  }

  public async execute(input: RemoteCommand): Promise<void> {
    // resolved copy, destination can be {$ref} too
    const currRec: RemoteCommand = this.variableService.replaceVariables(input);
    await this.comandHandler.handle(currRec.destination as string, currRec);
  }
}
