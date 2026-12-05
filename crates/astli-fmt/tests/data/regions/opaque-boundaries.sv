// A skipped item stays whole when its indentation drops.
module inside_skip;
  // Internal boundary
    logic flag;
    (* astli_fmt_skip *) initial begin
  // The indentation drops inside the skipped item.
       flag    =    1;
    end
  logic outside;
endmodule

// Moving a skipped item left could bring its hanging lines past the heading.
module hanging_skip;
  // Declarations
    logic flag;
        (* astli_fmt_skip *) initial begin
    flag    =    1;
        end
  logic outside;
endmodule

// An outdent at the start of a skipped item ends an implicit region.
module before_skip;
  // Before skipped process
    logic flag;
  (* astli_fmt_skip *) initial begin
       flag    =    1;
  end
  logic outside;
endmodule

// Strings and block comments cannot start new folds.
module marker_text;
  // Visible section
    string label_text = "// endregion";
    /* A block comment containing a marker:
       // region Example
       // endregion
    */
    logic member_flag;
  logic outside;
endmodule
