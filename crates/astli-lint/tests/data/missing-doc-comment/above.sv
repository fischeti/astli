// A licence header right above the first module, with a blank line
// between, documents nothing.

module header;
endmodule

/// A doc comment may have plain comments and attributes between it and
/// what it documents.
// A plain comment.
(* keep *)
module plain_between;
endmodule

(* keep *)
/// Or sit between the attributes and the keyword.
module after_attributes;
endmodule

/// A blank line detaches it.

module detached;
endmodule

module trailing; /// A doc comment after the header on its line.
endmodule

/** A block comment is no doc comment. */
module block;
endmodule

//////////////////////////////////////////////
// A banner rules off a section, documenting //
// nothing.                                   //
//////////////////////////////////////////////
module banner;
endmodule
