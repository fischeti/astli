// A time literal is a real in the time unit it is written under, rounded
// where it is given to an integral parameter unless it is a whole number of
// units.
module sub #(parameter int unsigned Delay = 1) ();
endmodule

module top;
  timeunit 1ns;
  timeprecision 1ps;
  localparam int unsigned Half = 1.5ns;
  localparam int unsigned Short = 100ps;
  localparam int unsigned Whole = 2ns;
  sub #(.Delay(250ps)) u_short ();
  sub #(.Delay(3ns)) u_whole ();
endmodule
