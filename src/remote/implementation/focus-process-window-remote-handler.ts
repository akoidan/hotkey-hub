import type {
  FocusProcessWindowRemoteCommand,
  FocusProcessWindowRemoteVariable,
} from '@/config/types/remote/window-commands-schema';
import type {RemoteCommand} from '@/config/types/remote/remote-commands';
import {CommandRemoteHandler} from '@/remote/command-remote-handler';

export class FocusProcessWindowRemoteHandler extends CommandRemoteHandler {
  canHandle(command: RemoteCommand): command is FocusProcessWindowRemoteCommand {
    return command.performOnRemote === 'focusProcessWindow';
  }

  // no focus-by-pid endpoint on the client: look up the process windows and focus the first (main) one
  async execute(destination: string, command: FocusProcessWindowRemoteCommand): Promise<void> {
    const {pid} = command.variables as FocusProcessWindowRemoteVariable;
    const {wids} = await this.clientService.process.getProcessInfo(destination, pid);
    if (!wids?.length) {
      throw Error(`Unable to focus process ${pid} on ${destination}, it has no windows`);
    }
    await this.clientService.window.setWindowActive(destination, wids[0]);
  }
}
