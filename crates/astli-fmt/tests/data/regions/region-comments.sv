// Inline and hidden comments leave the surrounding indentation alone.
module m;
logic a; // region Inline
// After inline
logic b;
// A flat comment
logic c;
logic d; // trailing comment
         // Continued at the same column.
         // More text in the same comment run.
logic e;
logic f;
(* astli_fmt_skip *) initial begin
   // Hidden comment
   f    =    1;
end
logic g;
// Visible comment
(* astli_fmt_skip *) initial begin
   f    =    2;
   // Hidden comment
end
logic h;
endmodule

module implicit;
 // Input
     logic [3:0] data;
     logic valid;
 // Result
     logic ready;
 // The declaration below is outside both regions.
 logic done;
endmodule
