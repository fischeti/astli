// Each first outdent ends the fold, regardless of the comment's spelling.
module mixed;
  // endregion Extra closer
  // By indentation
    // Data
      logic [7:0] data;
  // End of data
  logic outside;

  // region Flat pairs are ordinary comments
  logic flat;
  // endregion
endmodule

module uneven;
  // Only the first item is inside the fold.
      logic a;
  logic b;
      logic c;

  // A later deeper item does not create a fold.
  logic d;
      logic e;
endmodule
