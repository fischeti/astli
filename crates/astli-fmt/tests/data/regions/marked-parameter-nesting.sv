// Parameter headings close in order from the innermost section to its siblings.
module dma_engine #(
parameter int unsigned Revision=1,
  // > Channels
parameter int unsigned ChannelCount=4,

      // > AXI configuration
parameter int unsigned AddrWidth=40,
           // > Outstanding reads
parameter int unsigned MaxReadBursts=8, MaxReadBeats=64,
      // > Write buffering
parameter int unsigned WriteFifoDepth=16,
  // > Diagnostics
parameter bit EnableCounters=1'b1,
      // > Error log
parameter int unsigned ErrorLogDepth=8,

parameter bit EnableChecks=1'b1
) ();
endmodule
