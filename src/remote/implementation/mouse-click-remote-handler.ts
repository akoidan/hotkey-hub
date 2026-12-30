import type {MouseClickRemoteCommand, MouseClickRemoteVariable} from '@/config/types/remote/mouse-commands-schema';
import type {RemoteCommand} from '@/config/types/remote/remote-commands';
import {CommandRemoteHandler} from '@/remote/command-remote-handler';

export class MouseClickRemoteHandler extends CommandRemoteHandler {
  canHandle(command: RemoteCommand): command is MouseClickRemoteCommand {
    return command.performOnRemote === 'mouseClick';
  }

  async execute(destination: string, command: MouseClickRemoteCommand): Promise<void> {
    await this.clientService.mouse.click(destination, command.variables as MouseClickRemoteVariable);
  }
}
