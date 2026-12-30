import {z} from 'zod';

const globalDelaySchema = z.object({
  httpRequest: z.number()
    .default(6000)
    .describe('Timeout (in milliseconds) for HTTP request. If timeout is exceeded, request will fail and command will be terminated.')
    .optional(),

  httpRequestInit: z.number()
    .default(3000)
    .describe('Timeout (in milliseconds) for the first request to check all clients')
    .optional(),
})
  .strict()
  .optional()
  .prefault({})
  .describe('Request timeouts. To wait between commands use the delay command');

type DelayData = z.infer<typeof globalDelaySchema>

export {globalDelaySchema};
export type {DelayData};
