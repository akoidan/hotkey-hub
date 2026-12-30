import {z, type ZodType} from 'zod';
import {variableValueSchema} from '@/config/types/variables';
import {type UnknownCommand, unknownCommandSchema} from '@/config/types/commands';

// z.lazy requires manual type definition cause of reqursive type
interface TransactionLocalCommandShape {
  commands: UnknownCommand[];
  transaction: string;
  priority?: number;
}

const transactionLocalCommandSchema = z.lazy(() => z.object({
  commands: z.array(unknownCommandSchema)
    .describe('Commands to execute atomically in this transaction. All commands either succeed or fail together.'),
  priority: z.number().default(0).optional().describe('By default transactions are scheduled in FIFO (first in first out). ' +
    'The lower number the sooner it gets processed. Only 1 transaction with the same name is executed at once.'),
  transaction: z.union([variableValueSchema, z.string()])
    .describe('Name of the lock. Only 1 transaction with the same name runs at once, the others wait. ' +
      'Remote commands don\'t lock anything themselves: name it after a PC (destination) to keep other commands ' +
      'in transactions with that name off this PC until all commands in this block, including delays, are done.'),
}).strict()).describe('Run commands in a transaction.' +
  ' Prevents concurrent transactions with same name.' +
  ' Uses PC name for remote commands. Ensures atomic execution.') as any as ZodType<TransactionLocalCommandShape>;

type TransactionLocalCommand = z.infer<typeof transactionLocalCommandSchema>;

export {
  transactionLocalCommandSchema,
};

export type {
  TransactionLocalCommand,
};
