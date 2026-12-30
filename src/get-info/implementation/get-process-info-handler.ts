import {Injectable} from '@nestjs/common';
import {GetInfoRemoteCommand} from '@/config/types/get-commands/get-commands';
import {
  GetProcessMainWindowCommand,
  GetProcessMainWindowVariables,
} from '@/config/types/get-commands/get-process-commands-schema';
import {GetInfoHandler} from '@/get-info/get-info-handler';
import {ProcessResponseDto} from '@/client/dtos';

@Injectable()
export class GetProcessInfoHandler extends GetInfoHandler {
  canHandle(command: GetInfoRemoteCommand): command is GetProcessMainWindowCommand {
    return command.get === 'getProcessInfo';
  }

  protected async execute(destination: string, command: GetProcessMainWindowCommand): Promise<ProcessResponseDto> {
    return this.clientService.process.getProcessInfo(destination, (command.variables as GetProcessMainWindowVariables).pid);
  }
}
